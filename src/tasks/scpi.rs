use arrayvec::ArrayVec;
use defmt::*;
use embassy_sync::{
    blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal,
};
use heapless::{Deque, Vec};
use scpi::{
    Branch, Leaf, Root, cmd_both, cmd_nquery, cmd_qonly,
    error::Error as ScpiError,
    tree::{Node, prelude::*},
};

use crate::utils::RawResponse;

use super::{
    main::{MAIN_TASK_MESSAGES, MainTaskMessage},
    uart::UART_TX_DATA,
};

/// Channel for data coming from the UART RX Task.
pub const MAX_RX_COMMAND_LENGTH: usize = 128;
/// Data we received from the UART connection, line by line.
pub static UART_RX_DATA: Channel<CriticalSectionRawMutex, Vec<u8, MAX_RX_COMMAND_LENGTH>, 4> =
    Channel::new();

/// This is updated by the main task upon request (`MainTaskMessage::SendStateUpdateToScpiTask`)
pub static MAIN_TASK_STATE_FOR_SCPI_TASK: Signal<
    CriticalSectionRawMutex,
    MainTaskStateForScpiTask,
> = Signal::new();

/// Subset of the state stored within `MainTask` that the SCPI remote control task needs access to.
/// See `MainTask` for documentation on these struct fields.
pub struct MainTaskStateForScpiTask {
    pub angle_target: f32,
    pub motor_microsteps_target: i32,

    pub angle_current: f32,
    pub motor_microsteps_current: i32,

    pub angle_minimum: f32,
    pub angle_maximum: f32,

    pub motor_enable_wanted_local: bool,
    pub motor_enable_wanted_remote: bool,
    pub motor_enable: bool,

    pub voltage_lockout: bool,

    pub user_interface_locked: bool,
}

struct RotationPlatformDriver {
    error_queue: Deque<ScpiError, 8>,
    main_task_state: MainTaskStateForScpiTask,
}

impl RotationPlatformDriver {
    pub fn new() -> Self {
        Self {
            error_queue: Deque::new(),
            // this initial state is inconsequential, it is never read.
            main_task_state: MainTaskStateForScpiTask {
                angle_target: 0f32,
                motor_microsteps_target: 0,
                angle_current: 0f32,
                motor_microsteps_current: 0,
                angle_minimum: 0f32,
                angle_maximum: 0f32,
                motor_enable_wanted_local: false,
                motor_enable_wanted_remote: false,
                motor_enable: false,
                voltage_lockout: false,
                user_interface_locked: false,
            },
        }
    }
}

impl Device for RotationPlatformDriver {
    fn handle_error(&mut self, err: Error) {
        warn!("Error added to SCPI error queue: {}", Display2Format(&err));

        // .ok(): in case the queue is full, occurring errors are lost
        self.error_queue.push_back(err).ok();
    }
}

const SCPI_TREE: Node<RotationPlatformDriver> = Root![
    Leaf!(b"*IDN" => &IdnCommand),
    Branch![
        b"SYSTem";
        Leaf!(b"ERRor" => &ErrorCommand),
        Branch![b"LOCal";
            Leaf!(b"LOCK" => &LockCommand),
            Leaf!(b"UNLock" => &UnlockCommand)
        ]
    ],
    Branch![b"ROTAtion";
        Leaf!(b"ANGLE" => &AngleCommand),
        Leaf!(b"POSition" => &PositionCommand),
        Leaf!(b"REACHED" => &ReachedCommand),
        Branch![b"LIMit";
            Leaf!(b"UPPer" => &UpperLimitCommand),
            Leaf!(b"LOWer" => &LowerLimitCommand)
        ]
    ],
    Branch![b"MOTOR";
        Leaf!(b"ENABLED" => &MotorEnabledCommand),
        Leaf!(b"ENABLE_LOCal" => &MotorEnableLocalCommand),
        Leaf!(b"ENABLE_REMote" => &MotorEnableRemoteCommand),
        Leaf!(b"VOLTAGE_LOCKOUT" => &MotorVoltageLockoutCommand)
    ]
];

struct IdnCommand;
impl Command<RotationPlatformDriver> for IdnCommand {
    cmd_qonly!();

    fn query(
        &self,
        _device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        resp.data(RawResponse(crate::config::scpi::IDN_STRING.as_bytes()))
            .finish()
    }
}

/// `SYSTem:ERRor?` -> Returns e.g. `-113,"Undefined header"`
struct ErrorCommand;
impl Command<RotationPlatformDriver> for ErrorCommand {
    cmd_qonly!();

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let oldest_error = device
            .error_queue
            .pop_front()
            .unwrap_or(ScpiError::from(ErrorCode::NoError));

        resp.data(oldest_error).finish()
    }
}

/// Lock the local (front panel) controls.
/// `SYSTem:LOCal:LOCK` - locks the controls
/// `SYSTem:LOCal:LOCK?` -> Returns `1` (true) or `0` (false), depending on whether the front panel controls are currently locked.
struct LockCommand;
impl Command<RotationPlatformDriver> for LockCommand {
    cmd_both!();

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let locked = device.main_task_state.user_interface_locked;
        resp.data(locked).finish()
    }

    fn event(
        &self,
        _device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
    ) -> scpi::error::Result<()> {
        MAIN_TASK_MESSAGES
            .try_send(MainTaskMessage::SetUserInterfaceLocked(true))
            .map_err(|_| ErrorCode::OutOfMemory)?;
        Ok(())
    }
}

/// Unlock the local (front panel) controls.
/// `SYSTem:LOCal:UNLock`
struct UnlockCommand;
impl Command<RotationPlatformDriver> for UnlockCommand {
    cmd_nquery!();

    fn event(
        &self,
        _device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
    ) -> scpi::error::Result<()> {
        MAIN_TASK_MESSAGES
            .try_send(MainTaskMessage::SetUserInterfaceLocked(false))
            .map_err(|_| ErrorCode::OutOfMemory)?;
        Ok(())
    }
}

/// `ROTAtion:ANGLE <float>`, e.g. `ROTAtion:ANGLE 180.1`
/// `ROTAtion:ANGLE?` -> Returns e.g. `180.10`
struct AngleCommand;
impl Command<RotationPlatformDriver> for AngleCommand {
    cmd_both!();

    fn event(
        &self,
        _device: &mut RotationPlatformDriver,
        _context: &mut Context,
        mut params: Parameters,
    ) -> scpi::error::Result<()> {
        // Expect the first parameter to be a decimal float
        let angle: f32 = params.next_data()?;
        if angle.is_nan() || angle.is_infinite() || angle.is_subnormal() {
            return Err(ErrorCode::DataOutOfRange.into());
        }

        MAIN_TASK_MESSAGES
            .try_send(MainTaskMessage::SetAngleTarget(angle))
            .map_err(|_| ErrorCode::OutOfMemory)?;
        Ok(())
    }

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let angle = device.main_task_state.angle_target;
        resp.data(angle).finish()
    }
}

/// Gets the current actual rotational position of the platform.
/// `ROTAtion:POSition?` -> Returns e.g. `180.10`
struct PositionCommand;
impl Command<RotationPlatformDriver> for PositionCommand {
    cmd_qonly!();

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let angle = device.main_task_state.angle_current;
        resp.data(angle).finish()
    }
}

/// Outputs whether we have reached the destination angle and are holding it (motor enabled).
/// `ROTAtion:REACHED?` -> Returns `1` (true) or `0` (false)
struct ReachedCommand;
impl Command<RotationPlatformDriver> for ReachedCommand {
    cmd_qonly!();

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let reached_position = device.main_task_state.motor_microsteps_current
            == device.main_task_state.motor_microsteps_target;
        let reached_and_holding = reached_position && device.main_task_state.motor_enable;

        resp.data(reached_and_holding).finish()
    }
}

/// `ROTAtion:LIMit:UPPer <float>`, e.g. `ROTAtion:LIMit:UPPer 170.1`
/// `ROTAtion:LIMit:UPPer?` -> Returns e.g. `170.1`
struct UpperLimitCommand;
impl Command<RotationPlatformDriver> for UpperLimitCommand {
    cmd_both!();

    fn event(
        &self,
        _device: &mut RotationPlatformDriver,
        _context: &mut Context,
        mut params: Parameters,
    ) -> scpi::error::Result<()> {
        // Expect the first parameter to be a decimal float
        let angle: f32 = params.next_data()?;
        if angle.is_nan() || angle.is_infinite() || angle.is_subnormal() {
            return Err(ErrorCode::DataOutOfRange.into());
        }

        MAIN_TASK_MESSAGES
            .try_send(MainTaskMessage::SetAngleMaximum(angle))
            .map_err(|_| ErrorCode::OutOfMemory)?;
        Ok(())
    }

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let angle = device.main_task_state.angle_maximum;
        resp.data(angle).finish()
    }
}

/// `ROTAtion:LIMit:LOWer <float>`, e.g. `ROTAtion:LIMit:LOWer -170.1`
/// `ROTAtion:LIMit:LOWer?` -> Returns e.g. `-170.1`
struct LowerLimitCommand;
impl Command<RotationPlatformDriver> for LowerLimitCommand {
    cmd_both!();

    fn event(
        &self,
        _device: &mut RotationPlatformDriver,
        _context: &mut Context,
        mut params: Parameters,
    ) -> scpi::error::Result<()> {
        // Expect the first parameter to be a decimal float
        let angle: f32 = params.next_data()?;
        if angle.is_nan() || angle.is_infinite() || angle.is_subnormal() {
            return Err(ErrorCode::DataOutOfRange.into());
        }

        MAIN_TASK_MESSAGES
            .try_send(MainTaskMessage::SetAngleMinimum(angle))
            .map_err(|_| ErrorCode::OutOfMemory)?;
        Ok(())
    }

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let angle = device.main_task_state.angle_minimum;
        resp.data(angle).finish()
    }
}

/// Outputs whether the motor is currently enabled and thus either moving to a position or holding it.
/// `MOTOR:ENABLED?` -> Returns `1` (true) or `0` (false)
struct MotorEnabledCommand;
impl Command<RotationPlatformDriver> for MotorEnabledCommand {
    cmd_qonly!();

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let motor_enabled = device.main_task_state.motor_enable;

        resp.data(motor_enabled).finish()
    }
}

/// Outputs whether the motor enable button is currently pressed.
/// `MOTOR:ENABLE_LOCal?` -> Returns `1` (true) or `0` (false)
struct MotorEnableLocalCommand;
impl Command<RotationPlatformDriver> for MotorEnableLocalCommand {
    cmd_qonly!();

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let motor_enabled_wanted = device.main_task_state.motor_enable_wanted_local;

        resp.data(motor_enabled_wanted).finish()
    }
}

/// Allows disabling of the motor via remote interface. This is a set/get interface.
/// `MOTOR:ENABLE_REMote <bool>`, e.g. `MOTOR:ENABLE_REMote 1` to stop disabling the motor
/// `MOTOR:ENABLE_REMote?` -> Returns `1` (true) or `0` (false)
struct MotorEnableRemoteCommand;
impl Command<RotationPlatformDriver> for MotorEnableRemoteCommand {
    cmd_both!();

    fn event(
        &self,
        _device: &mut RotationPlatformDriver,
        _context: &mut Context,
        mut params: Parameters,
    ) -> scpi::error::Result<()> {
        // Expect the first parameter to be a boolean (0/1 in SCPI)
        let enable_wanted: bool = params.next_data()?;

        MAIN_TASK_MESSAGES
            .try_send(MainTaskMessage::SetEnableMotorWantedRemote(enable_wanted))
            .map_err(|_| ErrorCode::OutOfMemory)?;
        Ok(())
    }

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let enable_wanted = device.main_task_state.motor_enable_wanted_remote;
        resp.data(enable_wanted).finish()
    }
}

/// Outputs whether the motor is currently disabled because of abnormal voltage.
/// `MOTOR:VOLTAGE_LOCKOUT?` -> Returns `1` (true) or `0` (false)
struct MotorVoltageLockoutCommand;
impl Command<RotationPlatformDriver> for MotorVoltageLockoutCommand {
    cmd_qonly!();

    fn query(
        &self,
        device: &mut RotationPlatformDriver,
        _context: &mut Context,
        _params: Parameters,
        mut resp: ResponseUnit,
    ) -> scpi::error::Result<()> {
        let has_voltage_lockout = device.main_task_state.voltage_lockout;

        resp.data(has_voltage_lockout).finish()
    }
}

#[embassy_executor::task]
pub async fn scpi_task() -> ! {
    let mut device = RotationPlatformDriver::new();

    loop {
        let line = UART_RX_DATA.receive().await;

        // The mechanism for getting state from the main task to the SCPI task is as follows:
        // - Because the various command handlers (fn query() or fn event() methods)
        //   are not async due to the scpi library not supporting this, we cannot e.g. lock
        //   an async mutex in those handlers to get access to some state shared by the main state.
        // - Instead, we send a message to the main task after receiving a line that we would like
        //   to be sent an updated state. Doing it this way means the main task has to do less
        //   work on average, because main task state updates are expected to happen a lot more
        //   often than SCPI commands.
        // - We then wait for the main task to signal us the current state via `MAIN_TASK_STATE_FOR_SCPI_TASK`.
        // - The state is then stored inside the `RotationPlatformDriver` instance, which is the `device` parameter
        //   passed to all handler functions. This means the handler functions can then synchronously access an
        //   up-to-date copy of the main task's state.
        // - Some handler tasks might not actually need access to the main task state, e.g. handling `*IDN?`.
        //   We accept the inefficiency (messaging the main task would not be necessary) in those cases.
        MAIN_TASK_MESSAGES
            .send(MainTaskMessage::SendStateUpdateToScpiTask)
            .await;
        device.main_task_state = MAIN_TASK_STATE_FOR_SCPI_TASK.wait().await;

        // Prepare a context and buffer to put a response into
        let mut context = Context::default();
        // NOTE: The scpi library only supports arrayvec::ArrayVec, while the rest of this firmware
        // uses heapless::Vec. Related ticket: https://github.com/Atmelfan/scpi-rs/issues/32
        let mut response: ArrayVec<u8, 256> = ArrayVec::new();

        let res = SCPI_TREE.run(&line[..], &mut device, &mut context, &mut response);

        if res.is_ok() {
            UART_TX_DATA.write_all(response.as_slice()).await;
        }
    }
}
