use embassy_sync::{blocking_mutex::raw::ThreadModeRawMutex, channel::Channel};
use defmt::*;

use super::{
    motor::{MotorTaskMessage, MOTOR_TASK_MESSAGES},
    rotary_encoder::{self, Direction},
};

pub static MAIN_TASK_MESSAGES: Channel<ThreadModeRawMutex, MainTaskMessage, 8> = Channel::new();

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
}

struct MainTask {
    motor_microsteps_target: i32,
    motor_microsteps_current: i32,
    motor_enable: bool,
}

impl MainTask {
    fn new() -> Self {
        Self {
            motor_microsteps_target: 0,
            motor_microsteps_current: 0,
            motor_enable: false,
        }
    }

    async fn run(&mut self) -> ! {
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
            }
            MainTaskMessage::RotaryEncoderTurned { direction } => {
                self.motor_microsteps_target += match direction {
                    Direction::Clockwise => 10000,
                    Direction::CounterClockwise => -10000,
                };
                MOTOR_TASK_MESSAGES
                    .send(MotorTaskMessage::UpdateTarget {
                        microsteps_target: self.motor_microsteps_target,
                    })
                    .await;
            }
            MainTaskMessage::RotaryEncoderButtonPressed => {
                self.motor_enable = !self.motor_enable;
                MOTOR_TASK_MESSAGES
                    .send(MotorTaskMessage::SetEnable {
                        enable_motor: self.motor_enable,
                    })
                    .await;
            }
            MainTaskMessage::RotaryEncoderButtonReleased => {}
        }
    }
}

#[embassy_executor::task]
pub async fn main_task() -> ! {
    MainTask::new().run().await;
}
