use embassy_futures::select::{select, Either};
use embassy_stm32::{
    gpio::{Level, Output, Speed},
    peripherals,
};
use embassy_sync::{blocking_mutex::raw::ThreadModeRawMutex, channel::Channel, signal::Signal};
use embassy_time::Ticker;

use super::main::{MainTaskMessage, MAIN_TASK_MESSAGES};

pub enum MotorTaskMessage {
    UpdateTarget { microsteps_target: i32 },
    Zero,
    SetEnable { enable_motor: bool },
}

pub static MOTOR_TASK_MESSAGES: Channel<ThreadModeRawMutex, MotorTaskMessage, 4> = Channel::new();

struct MotorTask {
    microsteps_target: i32,
    microsteps_current: i32,
    enable_motor: bool,
}

impl MotorTask {
    fn new() -> Self {
        Self {
            microsteps_target: 0,
            microsteps_current: 0,
            enable_motor: false,
        }
    }

    async fn run(
        &mut self,
        pa1: peripherals::PA1,
        pb0: peripherals::PB0,
        pa0: peripherals::PA0,
    ) -> ! {
        // State of this task
        let mut microsteps_target: i32 = 0;
        let mut microsteps_current: i32 = 0;
        // We have both the pin state of the motor_en_n pin, as well as this boolean.
        // The state of `enable_motor` is only transferred to the pin state on
        // tick events, to ensure we are not disabling the motor in the middle of a step.
        let mut enable_motor: bool = false;

        // Hardware
        let mut motor_en_n = Output::new(pa1, Level::High, Speed::Low);
        let mut motor_dir = Output::new(pb0, Level::Low, Speed::Low);
        let mut motor_step = Output::new(pa0, Level::Low, Speed::Low);

        // This ticker runs 2 times per STEP signal period,
        // half of the ticks are just for setting the falling edge of the STEP signal
        // and the other half are for beginning a step pulse.
        let mut ticker = Ticker::every(crate::config::rotation_platform::STEP_DELAY / 2);

        loop {
            match select(ticker.next(), MOTOR_TASK_MESSAGES.receive()).await {
                Either::First(_) => {
                    // Timer tick
                    if motor_step.is_set_high() {
                        // We are in the middle of a step, we just need to do the falling edge
                        // on this tick and nothing else.
                        motor_step.set_low();
                        continue;
                    }

                    if !enable_motor {
                        if motor_en_n.is_set_low() {
                            // We have received a command to disable the motor
                            // since the last tick.
                            motor_en_n.set_high();

                            // Send a position update to the main task
                            MAIN_TASK_MESSAGES
                                .send(MainTaskMessage::MotorPositionUpdate {
                                    microsteps: microsteps_current,
                                })
                                .await;
                        }

                        // Motor is now disabled, this task does nothing else
                        continue;
                    }

                    let microsteps_delta = microsteps_target - microsteps_current;
                    if microsteps_delta == 0 {
                        // No need to move
                        continue;
                    }

                    let mut direction = microsteps_delta > 0;
                    microsteps_current += if direction { 1 } else { -1 };

                    // Send position update to the main task
                    // either if we are at the target position or periodically
                    // (sending one update per full step for now, could be a different approach as well)
                    if microsteps_delta == 0
                        || (microsteps_current
                            % crate::config::rotation_platform::MOTOR_DRIVER_MICROSTEPS)
                            == 0
                    {
                        MAIN_TASK_MESSAGES
                            .send(MainTaskMessage::MotorPositionUpdate {
                                microsteps: microsteps_current,
                            })
                            .await;
                    }

                    // Set DIR pin and begin a pulse on the STEP pin
                    if crate::config::rotation_platform::INVERT_ROTATION {
                        direction = !direction;
                    }
                    motor_dir.set_level(Level::from(direction));

                    // Rising edge on STEP pin
                    motor_en_n.set_high();
                }
                Either::Second(MotorTaskMessage::UpdateTarget {
                    microsteps_target: new_microsteps_target,
                }) => {
                    microsteps_target = new_microsteps_target;
                }
                Either::Second(MotorTaskMessage::Zero) => {
                    microsteps_target = 0;
                    microsteps_current = 0;
                }
                Either::Second(MotorTaskMessage::SetEnable {
                    enable_motor: new_enable_motor,
                }) => {
                    enable_motor = new_enable_motor;
                }
            }
        }
    }

    async fn process_message(&mut self) {}

    async fn on_tick(&mut self) {}
}

#[embassy_executor::task]
pub async fn motor_task(pa1: peripherals::PA1, pb0: peripherals::PB0, pa0: peripherals::PA0) {
    MotorTask::new().run(pa1, pb0, pa0).await;
}
