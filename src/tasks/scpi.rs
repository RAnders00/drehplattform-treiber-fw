use arrayvec::ArrayVec;
use defmt::*;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use heapless::{Deque, Vec};
use scpi::{
    Branch, Leaf, Root, cmd_nquery, cmd_qonly,
    error::Error as ScpiError,
    tree::{Node, prelude::*},
};

use crate::utils::RawResponse;

use super::{
    main::{MAIN_TASK_MESSAGES, MainTaskMessage},
    uart::UART_TX_DATA,
};

// Channel for data coming from the UART RX Task.
pub const MAX_RX_COMMAND_LENGTH: usize = 128;
pub static UART_RX_DATA: Channel<CriticalSectionRawMutex, Vec<u8, MAX_RX_COMMAND_LENGTH>, 4> =
    Channel::new();

struct RotationPlatformDriver {
    error_queue: Deque<ScpiError, 8>,
}

impl RotationPlatformDriver {
    pub fn new() -> Self {
        Self {
            error_queue: Deque::new(),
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
        const IDN_STRING: &str = concat!(
            "HTW Dresden,Drehplattform-Treiber,0001,",
            env!("CARGO_PKG_VERSION")
        );
        resp.data(RawResponse(IDN_STRING.as_bytes())).finish()
    }
}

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

struct LockCommand;
impl Command<RotationPlatformDriver> for LockCommand {
    cmd_nquery!();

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

#[embassy_executor::task]
pub async fn scpi_task() -> ! {
    let mut device = RotationPlatformDriver::new();

    loop {
        let line = UART_RX_DATA.receive().await;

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
