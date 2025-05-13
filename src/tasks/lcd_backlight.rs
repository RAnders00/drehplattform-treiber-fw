use defmt::*;
use embassy_stm32::{
    gpio::OutputType,
    peripherals,
    time::khz,
    timer::simple_pwm::{PwmPin, SimplePwm},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

/// Percentage (0 for 0%, 100 for 100%) of backlight brightness to set
pub static LCD_BACKLIGHT_BRIGHTNESS: Signal<CriticalSectionRawMutex, u8> = Signal::new();

struct LcdBacklightTask {
    pwm: SimplePwm<'static, peripherals::TIM1>,
}

impl LcdBacklightTask {
    fn new(pa8: peripherals::PA8, tim1: peripherals::TIM1) -> Self {
        let pwm_pin = PwmPin::new_ch1(pa8, OutputType::PushPull);
        Self {
            pwm: SimplePwm::new(
                tim1,
                Some(pwm_pin),
                None,
                None,
                None,
                khz(10),
                Default::default(),
            ),
        }
    }

    async fn run(&mut self) -> ! {
        let mut ch1 = self.pwm.ch1();
        ch1.enable();
        ch1.set_duty_cycle_fully_off();

        loop {
            let new_percentage = LCD_BACKLIGHT_BRIGHTNESS.wait().await;
            debug!("Setting LCD backlight to {}%", new_percentage);
            ch1.set_duty_cycle_percent(new_percentage);
        }
    }
}

#[embassy_executor::task]
pub async fn lcd_backlight_task(pa8: peripherals::PA8, tim1: peripherals::TIM1) -> ! {
    LcdBacklightTask::new(pa8, tim1).run().await
}
