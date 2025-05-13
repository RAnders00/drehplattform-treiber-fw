use defmt::*;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use num_traits::float::FloatCore;

use crate::tasks::{
    button::ButtonName,
    motor::{angle_to_steps, steps_to_angle},
};

use super::{
    gui::{CurrentlyEditing, GuiState, GUI_STATE},
    lcd_backlight::LCD_BACKLIGHT_BRIGHTNESS,
    motor::{MotorTaskMessage, MOTOR_TASK_MESSAGES},
    rotary_encoder::{self, Direction},
};

pub static MAIN_TASK_MESSAGES: Channel<CriticalSectionRawMutex, MainTaskMessage, 8> =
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
}

struct MainTask {
    motor_microsteps_target: i32,
    motor_microsteps_current: i32,
    motor_enable: bool,

    gui_state: GuiState,
}

impl MainTask {
    fn new() -> Self {
        Self {
            motor_microsteps_target: 0,
            motor_microsteps_current: 0,
            motor_enable: false,
            gui_state: GuiState {
                angle_target: 0f32,
                angle_current: 0f32,
                angle_minimum: -360f32,
                angle_maximum: 360f32,
                voltage_in: 24f32,
                user_interface_locked: false,
                zeroed: false,
                voltage_error: false,
                currently_editing: CurrentlyEditing::AngleTarget,
            },
        }
    }

    async fn run(&mut self) -> ! {
        self.update_zeroed();
        self.update_enabled().await;
        self.update_gui();
        LCD_BACKLIGHT_BRIGHTNESS.signal(100);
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
                self.gui_state.angle_current = steps_to_angle(microsteps);
                self.update_zeroed();
                self.update_gui();
            }
            MainTaskMessage::RotaryEncoderTurned { direction } => {
                let edited_variable = match self.gui_state.currently_editing {
                    CurrentlyEditing::AngleTarget => &mut self.gui_state.angle_target,
                    CurrentlyEditing::AngleMinimum => &mut self.gui_state.angle_minimum,
                    CurrentlyEditing::AngleMaximum => &mut self.gui_state.angle_maximum,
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

                if self.gui_state.angle_maximum < self.gui_state.angle_minimum {
                    // depending on what we just edited, we make it work by moving the other variable
                    match self.gui_state.currently_editing {
                        CurrentlyEditing::AngleTarget => defmt::unreachable!(),
                        CurrentlyEditing::AngleMinimum => {
                            self.gui_state.angle_maximum = self.gui_state.angle_minimum;
                        }
                        CurrentlyEditing::AngleMaximum => {
                            self.gui_state.angle_minimum = self.gui_state.angle_maximum;
                        }
                    }
                }

                // Clamp the current angle target to the potential new limits,
                // or if we edited the angle target, ensure it does not go beyond the limits
                self.gui_state.angle_target = self
                    .gui_state
                    .angle_target
                    .clamp(self.gui_state.angle_minimum, self.gui_state.angle_maximum);

                self.motor_microsteps_target = angle_to_steps(self.gui_state.angle_target);
                MOTOR_TASK_MESSAGES
                    .send(MotorTaskMessage::UpdateTarget {
                        microsteps_target: self.motor_microsteps_target,
                    })
                    .await;
                self.update_zeroed();
                self.update_gui();
            }
            MainTaskMessage::RotaryEncoderButtonPressed => {
                self.gui_state.currently_editing = self.gui_state.currently_editing.next();
                info!("Now editing {}", self.gui_state.currently_editing);
                self.update_gui();
            }
            MainTaskMessage::RotaryEncoderButtonReleased => {}
            MainTaskMessage::ZeroButtonPressed => {
                self.gui_state.angle_target = 0f32;
                self.gui_state.angle_current = 0f32;
                self.motor_microsteps_target = 0;
                self.motor_microsteps_current = 0;

                // Update these so they permit an angle of zero.
                self.gui_state.angle_minimum = f32::min(self.gui_state.angle_minimum, 0f32);
                self.gui_state.angle_maximum = f32::max(self.gui_state.angle_maximum, 0f32);
                // Examples cases:
                // we had min = -100, max = -50, they became min = -100 and max = 0
                // we had min = 100, max = 200, they became min = 0 and max = 200
                // -> this never breaks the self.gui_state.angle_maximum < self.gui_state.angle_minimum invariant

                MOTOR_TASK_MESSAGES.send(MotorTaskMessage::Zero).await;
                self.update_zeroed();
                self.update_gui();
            }
            MainTaskMessage::ZeroButtonReleased => {}
            MainTaskMessage::EnableMotorButtonPressed => {
                self.motor_enable = true;
                self.update_enabled().await;
            }
            MainTaskMessage::EnableMotorButtonReleased => {
                self.motor_enable = false;
                self.update_enabled().await;
            }
        }
    }

    fn update_zeroed(&mut self) {
        self.gui_state.zeroed =
            self.motor_microsteps_current == 0 && self.motor_microsteps_target == 0;
        ButtonName::Zero
            .led_state_signal()
            .signal(self.gui_state.zeroed);
    }

    async fn update_enabled(&self) {
        MOTOR_TASK_MESSAGES
            .send(MotorTaskMessage::SetEnable {
                enable_motor: self.motor_enable,
            })
            .await;
        ButtonName::EnableMotor
            .led_state_signal()
            .signal(self.motor_enable);
    }

    fn update_gui(&self) {
        GUI_STATE.signal(self.gui_state);
    }
}

#[embassy_executor::task]
pub async fn main_task() -> ! {
    MainTask::new().run().await;
}
