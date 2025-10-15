use defmt::*;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use num_traits::float::FloatCore;

use crate::tasks::{
    button::ButtonName,
    motor::{angle_to_steps, steps_to_angle},
    persistence::{PERSISTENCE_TASK_MESSAGES, PersistenceTaskMessage},
    scpi::{MAIN_TASK_STATE_FOR_SCPI_TASK, MainTaskStateForScpiTask},
};

use super::{
    gui::{CurrentlyEditing, GUI_STATE, GuiState},
    lcd_backlight::LCD_BACKLIGHT_BRIGHTNESS,
    motor::{MOTOR_TASK_MESSAGES, MotorTaskMessage},
    rotary_encoder::{self, Direction},
};

pub static MAIN_TASK_MESSAGES: Channel<CriticalSectionRawMutex, MainTaskMessage, 128> =
    Channel::new();

#[derive(defmt::Format)]
pub enum MainTaskMessage {
    MotorPositionUpdate {
        microsteps: i32,
    },
    RotaryEncoderTurned {
        direction: rotary_encoder::Direction,
    },
    RotaryEncoderButtonPressed,
    RotaryEncoderButtonReleased,
    ZeroButtonPressed,
    ZeroButtonReleased,
    EnableMotorButtonPressed,
    EnableMotorButtonReleased,
    InputVoltageSampled {
        /// The +24V input voltage (in Volts)
        voltage: f32,
    },
    /// Asks the main task to send a current copy of the main task's state to
    /// `MAIN_TASK_STATE_FOR_SCPI_TASK`. This is sent to the main task after
    /// receiving any command via UART, so that the command handlers can reference
    /// the current main task's state.
    SendStateUpdateToScpiTask,
    SetUserInterfaceLocked(bool),
    /// Set `angle_target` to this value. Note: The passed value can be out of the valid bounds,
    /// (however, Infinity, subnormal numbers and NaN should *not* be passed).
    /// `MainTask` will clamp it to valid bounds if it is not valid.
    SetAngleTarget(f32),
    /// Set `angle_minimum` to this value. Note: The passed value can be out of the valid bounds,
    /// (however, Infinity, subnormal numbers and NaN should *not* be passed).
    /// `MainTask` will clamp it to valid bounds if it is not valid.
    SetAngleMinimum(f32),
    /// Set `angle_maximum` to this value. Note: The passed value can be out of the valid bounds,
    /// (however, Infinity, subnormal numbers and NaN should *not* be passed).
    /// `MainTask` will clamp it to valid bounds if it is not valid.
    SetAngleMaximum(f32),
    /// Set `motor_enable_wanted_remote` to this value. See the docs below on
    /// `MainTask` for details.
    SetEnableMotorWantedRemote(bool),

    /// The persistence task has loaded initial values for these parameters from the last use
    /// after being asked to do so via `PersistenceTaskMessage::RecallAll`.
    InitialValuesFromPersistence {
        current_microsteps: i32,
        angle_minimum: f32,
        angle_maximum: f32,
    },
}

struct MainTask {
    angle_target: f32,
    motor_microsteps_target: i32,

    angle_current: f32,
    motor_microsteps_current: i32,

    angle_minimum: f32,
    angle_maximum: f32,

    /// Whether the green motor enable button is currently pressed, i.e. the
    /// local user wants the motor to be enabled.
    motor_enable_wanted_local: bool,
    /// Whether the remote user wants the motor to enabled (via SCPI commands).
    motor_enable_wanted_remote: bool,
    /// Whether we are actually allowing the motor to run. This becomes `true`
    /// if:
    /// 1. The voltage is the allowable range AND
    /// 2. `motor_enable_wanted_local` is true AND
    /// 3. `motor_enable_wanted_remote` is true
    motor_enable: bool,

    /// Voltage on the +24V input, in Volts. `None` initially, until the first sample is ready.
    last_voltage_sample: Option<f32>,
    /// Whether `last_voltage_sample` was outside the permitted range.
    voltage_lockout: bool,
    /// true if user inputs are currently locked through the remote control interface
    user_interface_locked: bool,

    /// The field that will be edited when the rotary encoder is turned.
    currently_editing: CurrentlyEditing,
}

impl MainTask {
    fn new() -> Self {
        Self {
            angle_target: 0f32,
            motor_microsteps_target: 0,
            angle_current: 0f32,
            motor_microsteps_current: 0,
            angle_minimum: crate::config::rotation_platform::MIN_ANGLE,
            angle_maximum: crate::config::rotation_platform::MAX_ANGLE,
            // will be updated according to the initial button state by the respective button task
            motor_enable_wanted_local: false,
            motor_enable_wanted_remote: true,
            motor_enable: false,
            last_voltage_sample: None,
            voltage_lockout: true,
            user_interface_locked: false,
            currently_editing: CurrentlyEditing::AngleTarget,
        }
    }

    async fn run(&mut self) -> ! {
        self.update_zeroed();
        self.update_enabled().await;
        self.update_gui();
        LCD_BACKLIGHT_BRIGHTNESS.signal(100);
        PERSISTENCE_TASK_MESSAGES
            .send(PersistenceTaskMessage::RecallAll)
            .await;
        loop {
            let message = MAIN_TASK_MESSAGES.receive().await;

            self.process_message(message).await;
        }
    }

    async fn process_message(&mut self, message: MainTaskMessage) {
        debug!("Main task message: {:?}", message);

        match message {
            MainTaskMessage::MotorPositionUpdate { microsteps } => {
                self.motor_microsteps_current = microsteps;
                self.angle_current = steps_to_angle(microsteps);
                self.update_zeroed();
                self.update_gui();

                if self.motor_microsteps_current == self.motor_microsteps_target {
                    PERSISTENCE_TASK_MESSAGES
                        .send(PersistenceTaskMessage::SaveCurrentMicrosteps(microsteps))
                        .await;
                }
            }
            MainTaskMessage::RotaryEncoderTurned { direction } => {
                if self.user_interface_locked {
                    return;
                }

                let edited_variable = match self.currently_editing {
                    CurrentlyEditing::AngleTarget => &mut self.angle_target,
                    CurrentlyEditing::AngleMinimum => &mut self.angle_minimum,
                    CurrentlyEditing::AngleMaximum => &mut self.angle_maximum,
                };

                *edited_variable += match direction {
                    Direction::Clockwise => 1f32,
                    Direction::CounterClockwise => -1f32,
                };
                *edited_variable = edited_variable.round();
                *edited_variable = edited_variable.clamp(
                    crate::config::rotation_platform::MIN_ANGLE,
                    crate::config::rotation_platform::MAX_ANGLE,
                );

                if self.angle_maximum < self.angle_minimum {
                    // depending on what we just edited, we make it work by moving the other variable
                    match self.currently_editing {
                        CurrentlyEditing::AngleTarget => defmt::unreachable!(),
                        CurrentlyEditing::AngleMinimum => {
                            self.angle_maximum = self.angle_minimum;
                        }
                        CurrentlyEditing::AngleMaximum => {
                            self.angle_minimum = self.angle_maximum;
                        }
                    }
                }

                // Clamp the current angle target to the potential new limits.
                self.angle_target = self
                    .angle_target
                    .clamp(self.angle_minimum, self.angle_maximum);

                self.motor_microsteps_target = angle_to_steps(self.angle_target);
                MOTOR_TASK_MESSAGES
                    .send(MotorTaskMessage::UpdateTarget {
                        microsteps_target: self.motor_microsteps_target,
                    })
                    .await;

                PERSISTENCE_TASK_MESSAGES
                    .send(PersistenceTaskMessage::SaveAngleMinimum(self.angle_minimum))
                    .await;
                PERSISTENCE_TASK_MESSAGES
                    .send(PersistenceTaskMessage::SaveAngleMaximum(self.angle_maximum))
                    .await;

                self.update_zeroed();
                self.update_gui();
            }
            MainTaskMessage::RotaryEncoderButtonPressed => {
                if self.user_interface_locked {
                    return;
                }

                self.currently_editing = self.currently_editing.next();
                info!("Now editing {}", self.currently_editing);
                self.update_gui();
            }
            MainTaskMessage::RotaryEncoderButtonReleased => {}
            MainTaskMessage::ZeroButtonPressed => {
                self.angle_target = 0f32;
                self.angle_current = 0f32;
                self.motor_microsteps_target = 0;
                self.motor_microsteps_current = 0;

                // Update these so they permit an angle of zero.
                self.angle_minimum = f32::min(self.angle_minimum, 0f32);
                self.angle_maximum = f32::max(self.angle_maximum, 0f32);
                // Examples cases:
                // we had min = -100, max = -50, they became min = -100 and max = 0
                // we had min = 100, max = 200, they became min = 0 and max = 200
                // -> this never breaks the self.gui_state.angle_maximum < self.gui_state.angle_minimum invariant

                MOTOR_TASK_MESSAGES.send(MotorTaskMessage::Zero).await;

                PERSISTENCE_TASK_MESSAGES
                    .send(PersistenceTaskMessage::SaveCurrentMicrosteps(
                        self.motor_microsteps_current,
                    ))
                    .await;
                PERSISTENCE_TASK_MESSAGES
                    .send(PersistenceTaskMessage::SaveAngleMinimum(self.angle_minimum))
                    .await;
                PERSISTENCE_TASK_MESSAGES
                    .send(PersistenceTaskMessage::SaveAngleMaximum(self.angle_maximum))
                    .await;

                self.update_zeroed();
                self.update_gui();
            }
            MainTaskMessage::ZeroButtonReleased => {}
            MainTaskMessage::EnableMotorButtonPressed => {
                self.motor_enable_wanted_local = true;
                self.update_enabled().await;
            }
            MainTaskMessage::EnableMotorButtonReleased => {
                self.motor_enable_wanted_local = false;
                self.update_enabled().await;
            }
            MainTaskMessage::InputVoltageSampled { voltage } => {
                self.last_voltage_sample = Some(voltage);
                self.update_enabled().await;
                self.update_gui();
            }
            MainTaskMessage::SetUserInterfaceLocked(locked) => {
                self.user_interface_locked = locked;
                self.update_gui();
            }
            MainTaskMessage::SendStateUpdateToScpiTask => {
                MAIN_TASK_STATE_FOR_SCPI_TASK.signal(MainTaskStateForScpiTask {
                    angle_target: self.angle_target,
                    motor_microsteps_target: self.motor_microsteps_target,
                    angle_current: self.angle_current,
                    motor_microsteps_current: self.motor_microsteps_current,
                    angle_minimum: self.angle_minimum,
                    angle_maximum: self.angle_maximum,
                    motor_enable_wanted_local: self.motor_enable_wanted_local,
                    motor_enable_wanted_remote: self.motor_enable_wanted_remote,
                    motor_enable: self.motor_enable,
                    voltage_lockout: self.voltage_lockout,
                    user_interface_locked: self.user_interface_locked,
                });
            }
            MainTaskMessage::SetAngleTarget(new_angle_target) => {
                self.angle_target = new_angle_target.clamp(self.angle_minimum, self.angle_maximum);
                self.motor_microsteps_target = angle_to_steps(self.angle_target);
                MOTOR_TASK_MESSAGES
                    .send(MotorTaskMessage::UpdateTarget {
                        microsteps_target: self.motor_microsteps_target,
                    })
                    .await;
                self.update_zeroed();
                self.update_gui();
            }
            MainTaskMessage::SetAngleMinimum(new_angle_minimum) => {
                self.angle_minimum = new_angle_minimum.clamp(
                    crate::config::rotation_platform::MIN_ANGLE,
                    crate::config::rotation_platform::MAX_ANGLE,
                );

                if self.angle_maximum < self.angle_minimum {
                    self.angle_maximum = self.angle_minimum;
                }

                // Clamp the current angle target to the new limits,
                // or if we edited the angle target, ensure it does not go beyond the limits
                self.angle_target = self
                    .angle_target
                    .clamp(self.angle_minimum, self.angle_maximum);

                self.motor_microsteps_target = angle_to_steps(self.angle_target);
                MOTOR_TASK_MESSAGES
                    .send(MotorTaskMessage::UpdateTarget {
                        microsteps_target: self.motor_microsteps_target,
                    })
                    .await;

                PERSISTENCE_TASK_MESSAGES
                    .send(PersistenceTaskMessage::SaveAngleMinimum(self.angle_minimum))
                    .await;
                PERSISTENCE_TASK_MESSAGES
                    .send(PersistenceTaskMessage::SaveAngleMaximum(self.angle_maximum))
                    .await;

                self.update_zeroed();
                self.update_gui();
            }
            MainTaskMessage::SetAngleMaximum(new_angle_maximum) => {
                self.angle_maximum = new_angle_maximum.clamp(
                    crate::config::rotation_platform::MIN_ANGLE,
                    crate::config::rotation_platform::MAX_ANGLE,
                );

                if self.angle_maximum < self.angle_minimum {
                    self.angle_minimum = self.angle_maximum;
                }

                // Clamp the current angle target to the new limits,
                // or if we edited the angle target, ensure it does not go beyond the limits
                self.angle_target = self
                    .angle_target
                    .clamp(self.angle_minimum, self.angle_maximum);

                self.motor_microsteps_target = angle_to_steps(self.angle_target);
                MOTOR_TASK_MESSAGES
                    .send(MotorTaskMessage::UpdateTarget {
                        microsteps_target: self.motor_microsteps_target,
                    })
                    .await;

                PERSISTENCE_TASK_MESSAGES
                    .send(PersistenceTaskMessage::SaveAngleMinimum(self.angle_minimum))
                    .await;
                PERSISTENCE_TASK_MESSAGES
                    .send(PersistenceTaskMessage::SaveAngleMaximum(self.angle_maximum))
                    .await;

                self.update_zeroed();
                self.update_gui();
            }
            MainTaskMessage::SetEnableMotorWantedRemote(enable) => {
                self.motor_enable_wanted_remote = enable;
                self.update_enabled().await;
                self.update_gui();
            }
            MainTaskMessage::InitialValuesFromPersistence {
                mut current_microsteps,
                angle_minimum,
                angle_maximum,
            } => {
                self.angle_target = steps_to_angle(current_microsteps);
                let angle_target_clamped = self.angle_target.clamp(
                    crate::config::rotation_platform::MIN_ANGLE,
                    crate::config::rotation_platform::MAX_ANGLE,
                );
                if self.angle_target != angle_target_clamped {
                    warn!(
                        "The current_microsteps value from storage ({}) was invalid (out of MIN_ANGLE/MAX_ANGLE bounds). Clamping to valid range.",
                        current_microsteps
                    );
                    self.angle_target = angle_target_clamped;
                    current_microsteps = angle_to_steps(self.angle_target);
                }
                self.motor_microsteps_target = current_microsteps;

                self.angle_current = self.angle_target;
                self.motor_microsteps_current = current_microsteps;

                self.angle_minimum = angle_minimum;
                let angle_minimum_clamped = self.angle_minimum.clamp(
                    crate::config::rotation_platform::MIN_ANGLE,
                    crate::config::rotation_platform::MAX_ANGLE,
                );
                if self.angle_minimum != angle_minimum_clamped {
                    warn!(
                        "The angle_minimum value from storage ({}) was invalid (out of MIN_ANGLE/MAX_ANGLE bounds). Clamping to valid range.",
                        self.angle_minimum
                    );
                    self.angle_minimum = angle_minimum_clamped;
                }

                self.angle_maximum = angle_maximum;
                let angle_maximum_clamped = self.angle_maximum.clamp(
                    crate::config::rotation_platform::MIN_ANGLE,
                    crate::config::rotation_platform::MAX_ANGLE,
                );
                if self.angle_maximum != angle_maximum_clamped {
                    warn!(
                        "The angle_maximum value from storage ({}) was invalid (out of MIN_ANGLE/MAX_ANGLE bounds). Clamping to valid range.",
                        self.angle_maximum
                    );
                    self.angle_maximum = angle_maximum_clamped;
                }

                if self.angle_maximum < self.angle_minimum {
                    warn!(
                        "angle_maximum was less than self.angle_minimum in storage. Correcting angle_minimum."
                    );
                    self.angle_minimum = self.angle_maximum;
                }

                // It is possible that the driver was shut off while there
                // was a move going on to move back into the range delimited
                // by angle_minimum/angle_maximum. In that case,
                // our loaded position (self.angle_target & self.angle_current)
                // will be OUTSIDE self.angle_minimum/self.angle_maximum by now.

                // In this case, we move the target to be inside the safe zone,
                // but do not move the current. This means that in this case,
                // the driver will immediately begin wanting to move on startup.
                let angle_target_clamped_to_safe_zone = self
                    .angle_target
                    .clamp(self.angle_minimum, self.angle_maximum);
                if self.angle_target != angle_target_clamped_to_safe_zone {
                    warn!(
                        "The driver was last shut off while outside the safe zone (angle_minimum/angle_maximum). The driver will perform a move on boot to get back just inside the safe zone."
                    );
                    self.angle_target = angle_target_clamped_to_safe_zone;
                    self.motor_microsteps_target = angle_to_steps(self.angle_target);
                }

                MOTOR_TASK_MESSAGES
                    .send(MotorTaskMessage::UpdateTargetAndCurrent {
                        microsteps_target: self.motor_microsteps_target,
                        microsteps_current: self.motor_microsteps_current,
                    })
                    .await;

                self.update_zeroed();
                self.update_gui();
            }
        }
    }

    fn update_zeroed(&mut self) {
        let zeroed = self.motor_microsteps_current == 0 && self.motor_microsteps_target == 0;
        ButtonName::Zero.led_state_signal().signal(zeroed);
    }

    async fn update_enabled(&mut self) {
        let voltage_lockout_previously = self.voltage_lockout;
        match self.last_voltage_sample {
            None => {
                self.voltage_lockout = true;
            }
            Some(voltage) => {
                self.voltage_lockout = !(crate::config::voltage::MIN_PERMISSIBLE_VOLTAGE
                    ..=crate::config::voltage::MAX_PERMISSIBLE_VOLTAGE)
                    .contains(&voltage);

                if !voltage_lockout_previously && self.voltage_lockout {
                    error!(
                        "Input voltage {}V is outside the permissible range between {}V and {}V. The motor is disabled in this state.",
                        voltage,
                        crate::config::voltage::MIN_PERMISSIBLE_VOLTAGE,
                        crate::config::voltage::MAX_PERMISSIBLE_VOLTAGE
                    );
                }

                if voltage_lockout_previously && !self.voltage_lockout {
                    info!(
                        "Input voltage ({}V) has returned to permissible range; Input voltage lockout lifted.",
                        voltage
                    )
                }
            }
        }
        self.motor_enable = self.motor_enable_wanted_local
            && self.motor_enable_wanted_remote
            && !self.voltage_lockout;

        MOTOR_TASK_MESSAGES
            .send(MotorTaskMessage::SetEnable {
                enable_motor: self.motor_enable,
            })
            .await;
        ButtonName::EnableMotor
            .led_state_signal()
            .signal(self.motor_enable);
    }

    fn update_gui(&mut self) {
        let gui_state = GuiState {
            angle_target: self.angle_target,
            angle_current: self.angle_current,
            angle_minimum: self.angle_minimum,
            angle_maximum: self.angle_maximum,
            last_voltage_sample: self.last_voltage_sample,
            voltage_lockout: self.voltage_lockout,
            user_interface_locked: self.user_interface_locked,
            motor_disabed_by_remote_interface: !self.motor_enable_wanted_remote,
            zeroed: self.motor_microsteps_current == 0 && self.motor_microsteps_target == 0,
            currently_editing: self.currently_editing,
        };

        GUI_STATE.signal(gui_state);
    }
}

#[embassy_executor::task]
pub async fn main_task() -> ! {
    MainTask::new().run().await;
}
