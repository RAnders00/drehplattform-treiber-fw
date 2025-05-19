use embassy_stm32::{
    Peripheral,
    exti::ExtiInput,
    gpio::{Level, Output, Pin, Speed},
    peripherals,
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Duration, Timer};

use crate::debounce::DebouncedExtiInput;

use super::main::{MAIN_TASK_MESSAGES, MainTaskMessage};

static ZERO_BTN_LED_STATE: Signal<CriticalSectionRawMutex, bool> = Signal::new();
static ENABLE_MOTOR_BTN_LED_STATE: Signal<CriticalSectionRawMutex, bool> = Signal::new();

/// Differentiates between the different buttons in this controller.
pub enum ButtonName {
    /// The blue button for zeroing the rotation.
    Zero,
    /// The green button for enabling/disabling the motor drive.
    EnableMotor,
}

impl ButtonName {
    /// Use this signal to set the illumination (LED) state of this button.
    /// true = illuminated, false = dark
    pub fn led_state_signal(&self) -> &Signal<CriticalSectionRawMutex, bool> {
        match self {
            ButtonName::Zero => &ZERO_BTN_LED_STATE,
            ButtonName::EnableMotor => &ENABLE_MOTOR_BTN_LED_STATE,
        }
    }

    pub fn pressed_message(&self) -> MainTaskMessage {
        match self {
            ButtonName::Zero => MainTaskMessage::ZeroButtonPressed,
            ButtonName::EnableMotor => MainTaskMessage::EnableMotorButtonPressed,
        }
    }

    pub fn released_message(&self) -> MainTaskMessage {
        match self {
            ButtonName::Zero => MainTaskMessage::ZeroButtonReleased,
            ButtonName::EnableMotor => MainTaskMessage::EnableMotorButtonReleased,
        }
    }

    pub fn is_latching(&self) -> bool {
        match self {
            ButtonName::Zero => false,
            ButtonName::EnableMotor => true,
        }
    }
}

struct ButtonInputTask {
    button_name: ButtonName,
    btn_debounced: DebouncedExtiInput<'static>,
}

impl ButtonInputTask {
    fn new<Bt: Pin>(
        button_name: ButtonName,
        btn_pin: impl Peripheral<P = Bt> + 'static,
        btn_exti_ch: impl Peripheral<P = Bt::ExtiChannel> + 'static,
    ) -> Self {
        Self {
            button_name,
            btn_debounced: DebouncedExtiInput::new(
                ExtiInput::new(btn_pin, btn_exti_ch, embassy_stm32::gpio::Pull::Down),
                Duration::from_millis(10),
            ),
        }
    }

    async fn run(&mut self) -> ! {
        let mut level = if self.button_name.is_latching() {
            // This way, we generate a "pressed" event if the button is already pressed on boot
            Level::Low
        } else {
            self.btn_debounced.get_level()
        };

        loop {
            match level {
                Level::High => {
                    self.btn_debounced.wait_for_low().await;
                    level = Level::Low;
                    MAIN_TASK_MESSAGES
                        .send(self.button_name.released_message())
                        .await;
                }
                Level::Low => {
                    self.btn_debounced.wait_for_high().await;
                    level = Level::High;
                    MAIN_TASK_MESSAGES
                        .send(self.button_name.pressed_message())
                        .await;
                }
            }
        }
    }
}

struct LedOutputTask {
    button_name: ButtonName,
    led_output: Output<'static>,
}

impl LedOutputTask {
    fn new<Led: Pin>(button_name: ButtonName, led_pin: impl Peripheral<P = Led> + 'static) -> Self {
        Self {
            button_name,
            led_output: Output::new(led_pin, Level::Low, Speed::Low),
        }
    }

    async fn run(&mut self) -> ! {
        // Illumination test
        self.led_output.set_high();
        Timer::after(crate::config::buttons::ILLUMINATION_TEST_DURATION).await;
        self.led_output.set_low();

        let state_signal = self.button_name.led_state_signal();
        loop {
            let new_state = state_signal.wait().await;
            self.led_output.set_level(Level::from(new_state));
        }
    }
}

#[embassy_executor::task]
pub async fn zero_btn_input_task(pc3: peripherals::PC3, exti3: peripherals::EXTI3) -> ! {
    ButtonInputTask::new(ButtonName::Zero, pc3, exti3)
        .run()
        .await
}

#[embassy_executor::task]
pub async fn zero_btn_output_task(pc11: peripherals::PC11) -> ! {
    LedOutputTask::new(ButtonName::Zero, pc11).run().await
}

#[embassy_executor::task]
pub async fn enable_btn_input_task(pc4: peripherals::PC4, exti4: peripherals::EXTI4) -> ! {
    ButtonInputTask::new(ButtonName::EnableMotor, pc4, exti4)
        .run()
        .await
}

#[embassy_executor::task]
pub async fn enable_btn_output_task(pc12: peripherals::PC12) -> ! {
    LedOutputTask::new(ButtonName::EnableMotor, pc12)
        .run()
        .await
}
