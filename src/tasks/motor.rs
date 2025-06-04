use defmt::*;
use embassy_futures::select::{Either, select};
use embassy_stm32::{
    gpio::{Level, Output, Speed},
    peripherals,
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel};
use embassy_time::Ticker;
use num_traits::float::FloatCore;

use super::main::{MAIN_TASK_MESSAGES, MainTaskMessage};

#[derive(defmt::Format)]
pub enum MotorTaskMessage {
    /// The motor task is being told to move the motor to this position.
    UpdateTarget {
        microsteps_target: i32,
    },
    /// Update both the target and the current microsteps.
    /// This is used at boot of the driver to restore the last position
    /// before shutdown
    UpdateTargetAndCurrent {
        microsteps_target: i32,
        microsteps_current: i32,
    },
    Zero,
    SetEnable {
        enable_motor: bool,
    },
}

pub static MOTOR_TASK_MESSAGES: Channel<CriticalSectionRawMutex, MotorTaskMessage, 32> =
    Channel::new();

struct MotorTask {
    // Hardware
    motor_en_n: Output<'static>,
    motor_dir: Output<'static>,
    motor_step: Output<'static>,

    // State
    microsteps_target: i32,
    microsteps_current: i32,
    /// We have both the pin state of the motor_en_n pin, as well as this boolean.
    /// The state of `enable_motor` is only transferred to the pin state on
    /// tick events, to ensure we are not disabling the motor in the middle of a step.
    enable_motor: bool,
}

impl MotorTask {
    fn new(pa1: peripherals::PA1, pb0: peripherals::PB0, pa0: peripherals::PA0) -> Self {
        Self {
            motor_en_n: Output::new(pa1, Level::High, Speed::Low),
            motor_dir: Output::new(pb0, Level::Low, Speed::Low),
            motor_step: Output::new(pa0, Level::Low, Speed::Low),

            microsteps_target: 0,
            microsteps_current: 0,
            enable_motor: false,
        }
    }

    async fn run(&mut self) -> ! {
        // This ticker runs 2 times per STEP signal period,
        // half of the ticks are just for setting the falling edge of the STEP signal
        // and the other half are for beginning a step pulse.
        let mut ticker = Ticker::every(crate::config::rotation_platform::STEP_DELAY / 2);

        loop {
            match select(ticker.next(), MOTOR_TASK_MESSAGES.receive()).await {
                Either::First(_) => {
                    self.on_tick().await;
                }
                Either::Second(message) => self.process_message(message).await,
            }
        }
    }

    async fn process_message(&mut self, message: MotorTaskMessage) {
        debug!("Motor task message: {:?}", message);

        match message {
            MotorTaskMessage::UpdateTarget {
                microsteps_target: new_microsteps_target,
            } => {
                self.microsteps_target = new_microsteps_target;
            }
            MotorTaskMessage::UpdateTargetAndCurrent {
                microsteps_target,
                microsteps_current,
            } => {
                self.microsteps_target = microsteps_target;
                self.microsteps_current = microsteps_current;
            }
            MotorTaskMessage::Zero => {
                self.microsteps_target = 0;
                self.microsteps_current = 0;
            }
            MotorTaskMessage::SetEnable {
                enable_motor: new_enable_motor,
            } => {
                self.enable_motor = new_enable_motor;
            }
        }
    }

    async fn on_tick(&mut self) {
        if self.motor_step.is_set_high() {
            // We are in the middle of a step, we just need to do the falling edge
            // on this tick and nothing else.
            self.motor_step.set_low();
            return;
        }

        if !self.enable_motor {
            if self.motor_en_n.is_set_low() {
                // We have received a command to disable the motor
                // since the last tick.
                self.motor_en_n.set_high();

                // Send a position update to the main task
                MAIN_TASK_MESSAGES
                    .send(MainTaskMessage::MotorPositionUpdate {
                        microsteps: self.microsteps_current,
                    })
                    .await;
            }

            // Motor is now disabled, this task does nothing else
            return;
        }
        self.motor_en_n.set_low();

        let microsteps_delta = self.microsteps_target - self.microsteps_current;
        if microsteps_delta == 0 {
            // No need to move
            return;
        }

        let mut direction = microsteps_delta > 0;
        self.microsteps_current += if direction { 1 } else { -1 };

        // Send position update to the main task
        // either if we are at the target position (abs(delta)==1, i.e. the last step)
        // or periodically (sending one update per full step for now, could be a different approach as well)
        if microsteps_delta == 1
            || microsteps_delta == -1
            || (self.microsteps_current % crate::config::rotation_platform::MOTOR_DRIVER_MICROSTEPS)
                == 0
        {
            let send_result = MAIN_TASK_MESSAGES.try_send(MainTaskMessage::MotorPositionUpdate {
                microsteps: self.microsteps_current,
            });

            if send_result.is_err() {
                warn!(
                    "From motor task: Cannot update position in main task (message queue is full)"
                );
            }
        }

        // Set DIR pin and begin a pulse on the STEP pin
        if crate::config::rotation_platform::INVERT_ROTATION {
            direction = !direction;
        }
        self.motor_dir.set_level(Level::from(direction));

        // Rising edge on STEP pin
        self.motor_step.set_high();
    }
}

pub fn angle_to_steps(angle: f32) -> i32 {
    let steps_f32 = (crate::config::rotation_platform::MOTOR_DRIVER_MICROSTEPS as f32
        * crate::config::rotation_platform::WORM_GEAR_DIVISOR as f32
        * angle)
        / crate::config::rotation_platform::STEP_ANGLE_DEGREES;

    steps_f32.round() as i32
}

pub fn steps_to_angle(steps: i32) -> f32 {
    (steps as f32 * crate::config::rotation_platform::STEP_ANGLE_DEGREES)
        / (crate::config::rotation_platform::MOTOR_DRIVER_MICROSTEPS as f32
            * crate::config::rotation_platform::WORM_GEAR_DIVISOR as f32)
}

#[embassy_executor::task]
pub async fn motor_task(pa1: peripherals::PA1, pb0: peripherals::PB0, pa0: peripherals::PA0) {
    MotorTask::new(pa1, pb0, pa0).run().await;
}
