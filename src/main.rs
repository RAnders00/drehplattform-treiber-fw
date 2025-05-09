#![no_main]
#![no_std]

use core::fmt::Write;

use drehplattform_treiber_fw::debounce::DebouncedExtiInput;
use drehplattform_treiber_fw::tasks::motor::motor_task;
use drehplattform_treiber_fw::{
    self as _,
    tasks::{main::main_task, rotary_encoder::rotary_encoder_task},
}; // global logger + panicking-behavior + memory layout

use defmt::*;
use embassy_executor::Spawner;
use embassy_stm32::adc::{Adc, SampleTime, Vref, ADC_MAX, VDDA_CALIB_MV};
use embassy_stm32::exti::ExtiInput;
use embassy_stm32::gpio::{OutputType, Pull};
use embassy_stm32::time::mhz;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_stm32::usart::Uart;
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_stm32::{
    gpio::{Level, Output, Speed},
    spi::Spi,
    time::khz,
    Config,
};
use embassy_time::{Delay, Duration, Ticker, Timer};
use embedded_graphics::pixelcolor::raw::RawU16;
use embedded_graphics::pixelcolor::Rgb565;
use embedded_graphics::prelude::{RawData, WebColors};
use embedded_hal_bus::spi::{ExclusiveDevice, NoDelay};
use heapless::{String, Vec};
use ili9341::Ili9341;

bind_interrupts!(struct Irqs {
    USART1 => embassy_stm32::usart::InterruptHandler<embassy_stm32::peripherals::USART1>;
    ADC1_2 => embassy_stm32::adc::InterruptHandler<embassy_stm32::peripherals::ADC2>;
});

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let mut config = Config::default();
    {
        use embassy_stm32::rcc::*;
        // This makes use of the more precise 8 MHz external clock (HSE) provided by the onboard ST-Link
        // compared to the internal less precise 8 MHz RC oscillator (HSI).
        config.rcc.hsi = false;
        config.rcc.hse = Some(Hse {
            freq: mhz(8),
            mode: HseMode::Bypass,
        });
        // 8 MHz * 9 = 72 MHz (maximum frequency for our chip)
        config.rcc.pll = Some(Pll {
            src: PllSource::HSE,
            prediv: PllPreDiv::DIV1,
            mul: PllMul::MUL9,
        });
        // Use the output of this PLL as the system clock
        config.rcc.sys = Sysclk::PLL1_P;
        // AHB and APB1 run at 72 MHz (max.), APB2 at 36 MHz (max.)
        config.rcc.ahb_pre = AHBPrescaler::DIV1;
        config.rcc.apb1_pre = APBPrescaler::DIV2;
        config.rcc.apb2_pre = APBPrescaler::DIV1;

        // ADC1 and ADC2 at 72 MHz
        config.rcc.adc = AdcClockSource::Pll(AdcPllPrescaler::DIV1);

        // For the RTC, we have an external 32.768kHz oscillator onboard that
        // we want to enable
        config.rcc.ls = LsConfig::default_lse();
    }
    let p = embassy_stm32::init(config);
    info!(
        "{} {} running",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    );

    // unwrap!(spawner.spawn(uart_worker(p.USART1, p.PA10, p.PA9, p.DMA1_CH4, p.DMA1_CH5)));
    // unwrap!(spawner.spawn(enable_button_worker(p.PC4, p.EXTI4, p.PC12)));
    // unwrap!(spawner.spawn(zero_button_worker(p.PC3, p.EXTI3, p.PC11)));
    // unwrap!(spawner.spawn(voltage_monitor_worker(p.ADC2, p.PA4)));

    spawner.must_spawn(main_task());
    spawner.must_spawn(motor_task(p.PA1, p.PB0, p.PA0));
    spawner.must_spawn(rotary_encoder_task(p.PC0, p.PC1, p.PC2, p.EXTI2));

    // let lcd_mosi_pin = p.PB5; // SPI3_MOSI
    // let lcd_cs_pin = p.PA15; // GPIO Output (could theoretically also be SPI3_NSS)
    // let lcd_dc_pin = p.PB1; // GPIO Output
    // let lcd_rst_pin = p.PB15; // GPIO Output
    // let lcd_backlight_pin = p.PA8; // TIM1_CH1 for PWM or GPIO Output
    // let lcd_sck_pin = p.PC10; // SPI3_SCK
    //                           // SPI3 is connected to the APB1 bus (see RM0361 Table 3), which runs at 36 MHz
    //                           // (72 MHz SYSCLK -> /1 AHB Prescaler = 72 MHz HCLK -> /2 APHB1 Prescaler = 36 MHz PCLK1)
    //                           // This is the maximum possible frequency for SPI2/APB1.

    // let mut lcd_spi_config = embassy_stm32::spi::Config::default();
    // // The ILI6341 specifies a minimum clock period of 150ns (= max. 6.67 MHz SCK)
    // // The SPI frequency is derived using the SPI prescaler, which can be set
    // // 2, 4, 8, 16, 32, 64, 128 or 256 (dividing the 36 MHz APB1 clock (=PCLK1)).
    // // The prescaler is set to 8, which gives a frequency of 4.5 MHz.
    // // See also: https://community.st.com/t5/missing-articles/how-is-my-spi-s-baudrate-calculated-using-stm32cubemx/td-p/49592
    // lcd_spi_config.frequency = khz(4_500);

    // // DMA2 CH2 is used for SPI3_TX (see Table 76 in reference manual RM0316)
    // let spi2 = Spi::new_txonly(
    //     p.SPI3,
    //     lcd_sck_pin,
    //     lcd_mosi_pin,
    //     p.DMA2_CH2,
    //     lcd_spi_config,
    // );
    // // Data/Command pin (DC)
    // let lcd_dc: Output<'_> = Output::new(lcd_dc_pin, Level::High, Speed::Low);
    // // Chip Select pin (CS)
    // let lcd_cs = Output::new(lcd_cs_pin, Level::High, Speed::Low);

    // // The LCD is the only device on the SPI1 bus, so we can use a SpiDevice
    // // implementation that always sets CS high and implements no sharing
    // // of the bus with other SpiDevice instances.
    // // TODO: figure out if NoDelay is correct
    // let lcd_spi = unwrap!(ExclusiveDevice::new(spi2, lcd_cs, NoDelay));

    // let lcd_spi_2 = display_interface_spi::SPIInterface::new(lcd_spi, lcd_dc);

    // let lcd_rst = Output::new(lcd_rst_pin, Level::High, Speed::Low);

    // unwrap!(spawner.spawn(backlight_blinker(lcd_backlight_pin, p.TIM1)));

    // let mut lcd = Ili9341::new(
    //     lcd_spi_2,
    //     lcd_rst,
    //     &mut Delay,
    //     ili9341::Orientation::Landscape,
    //     ili9341::DisplaySize240x320,
    // )
    // .expect("Failed to initialize Ili9341 instance"); // unwrap! cannot be used, since DisplayError does not implement demft::Format

    // lcd.clear_screen(RawU16::from(Rgb565::CSS_SPRING_GREEN).into_inner())
    //     .expect("draw");

    core::future::pending::<()>().await;
}

#[embassy_executor::task]
async fn blinker(mut led: Output<'static>, interval: Duration) {
    loop {
        led.set_high();
        Timer::after(interval).await;
        led.set_low();
        Timer::after(interval).await;
    }
}

#[embassy_executor::task]
async fn backlight_blinker(lcd_backlight_pin: peripherals::PA8, tim1: peripherals::TIM1) {
    let lcd_backlight_pwm_pin = PwmPin::new_ch1(lcd_backlight_pin, OutputType::PushPull);
    let mut pwm = SimplePwm::new(
        tim1,
        Some(lcd_backlight_pwm_pin),
        None,
        None,
        None,
        khz(10),
        Default::default(),
    );
    let mut ch1 = pwm.ch1();
    ch1.enable();

    loop {
        for n in 0..=4 {
            ch1.set_duty_cycle_fraction(n, 4);
            Timer::after(Duration::from_millis(1000)).await;
        }
    }
}

#[embassy_executor::task]
async fn uart_worker(
    usart1: peripherals::USART1,
    pa10: peripherals::PA10,
    pa9: peripherals::PA9,
    dma1_ch4: peripherals::DMA1_CH4,
    dma1_ch5: peripherals::DMA1_CH5,
) {
    let mut usart1_config = embassy_stm32::usart::Config::default();
    usart1_config.baudrate = 115_200;
    let mut usart = Uart::new(
        usart1,
        /*rx=*/ pa10,
        /*tx=*/ pa9,
        Irqs,
        /*tx_dma=*/ dma1_ch4,
        /*rx_dma=*/ dma1_ch5,
        usart1_config,
    )
    .unwrap();

    for n in 0..8 {
        let mut s: String<128> = String::new();
        core::write!(&mut s, "Hello DMA World {}!\r\n", n).unwrap();

        unwrap!(usart.write(s.as_bytes()).await);
        info!("wrote DMA {}", n);
    }

    loop {
        let mut vec = Vec::<u8, 128>::new();
        unwrap!(vec.resize_default(vec.capacity()));
        let num_read = match usart.read_until_idle(&mut vec).await {
            Ok(n) => n,
            Err(e) => {
                error!("Error reading from USART: {:?}", e);
                continue;
            }
        };
        vec.truncate(num_read);

        let vec_copy = vec.clone();
        match String::from_utf8(vec) {
            Ok(s) => {
                info!("Received {} bytes of valid UTF-8: {:?}", s.len(), s);
            }
            Err(_) => {
                error!(
                    "Received {} bytes of **in**valid UTF-8: {=[u8]:02X}",
                    vec_copy.len(),
                    vec_copy
                );
                continue;
            }
        };
    }
}

#[embassy_executor::task]
async fn enable_button_worker(
    pc4: peripherals::PC4,
    exti4: peripherals::EXTI4,
    pc12: peripherals::PC12,
) {
    let btn = ExtiInput::new(pc4, exti4, Pull::Down);
    let mut btn_debounced = DebouncedExtiInput::new(btn, Duration::from_millis(10));
    let mut btn_led = Output::new(pc12, Level::High, Speed::Low);
    Timer::after(Duration::from_millis(500)).await;
    let mut level = btn_debounced.get_level();
    btn_led.set_level(level);

    loop {
        match level {
            Level::High => {
                btn_debounced.wait_for_low().await;
                level = Level::Low;
                info!("Enable button released");
            }
            Level::Low => {
                btn_debounced.wait_for_high().await;
                level = Level::High;
                info!("Enable button pressed");
            }
        }
        btn_led.set_level(level);
    }
}

#[embassy_executor::task]
async fn zero_button_worker(
    pc3: peripherals::PC3,
    exti3: peripherals::EXTI3,
    pc11: peripherals::PC11,
) {
    let btn = ExtiInput::new(pc3, exti3, Pull::Down);
    let mut btn_debounced = DebouncedExtiInput::new(btn, Duration::from_millis(10));
    let mut btn_led = Output::new(pc11, Level::High, Speed::Low);
    // Test the indicator LED on startup
    Timer::after(Duration::from_millis(500)).await;
    let mut level = btn_debounced.get_level();
    btn_led.set_level(level);

    loop {
        match level {
            Level::High => {
                btn_debounced.wait_for_low().await;
                level = Level::Low;
                info!("Zero button released");
            }
            Level::Low => {
                btn_debounced.wait_for_high().await;
                level = Level::High;
                info!("Zero button pressed");
            }
        }
        btn_led.set_level(level);
    }
}

#[embassy_executor::task]
async fn voltage_monitor_worker(adc2: peripherals::ADC2, mut pa4: peripherals::PA4) {
    let mut adc = Adc::new(adc2, Irqs);

    // Vrefint is a special channel that connects a chip-internal voltage reference
    // to the ADC. This is used to measure the actual supply voltage (VDDA) of the chip
    // the following way:
    //
    // In the production process, exactly 3.3V are supplied to the chip and a
    // reading of Vrefint is taken. This value is stored in read-only memory.
    // This value is called Vrefint_cal.
    let vrefint_cal = Vref.value();
    // We then take a reading of Vrefint ourselves:
    let mut vrefint = adc.enable_vref();
    // According to the datasheet (STM32F303RE, section 6.3.4), we must
    // sample for at least 2.2µs
    // 72 MHz * 2.2µs = 158 clock cycles at least
    adc.set_sample_time(SampleTime::CYCLES181_5);
    let vrefint_data = adc.read(&mut vrefint).await;
    debug!(
        "Vrefint_cal: {}, Vrefint_data: {}",
        vrefint_cal, vrefint_data
    );

    // This allows us to calculate the actual supply voltage (VDDA) of the chip
    // using the following formula:
    // VDDA = 3.3V * Vrefint_cal / Vrefint_data
    // See also reference manual RM0316, section 15.3.32
    let vdda = (VDDA_CALIB_MV as f32) * (f32::from(vrefint_cal) / f32::from(vrefint_data));
    debug!("VDDA: {} mV", vdda);

    // ADC readings are relative to the supply voltage (VDDA), which we just calculated,
    // so we can now use this to convert the ADC readings to millivolts:
    let convert_to_millivolts = |adc_sample: u16| {
        // This formula can be found in section 15.3.32 of reference manual RM0316
        vdda * (f32::from(adc_sample) / ADC_MAX as f32)
    };

    let mut ticker = Ticker::every(Duration::from_secs(5));
    loop {
        ticker.next().await;
        let pa4_reading = adc.read(&mut pa4).await;
        let pa4_millivolts = convert_to_millivolts(pa4_reading);

        let calib_24v_divider = 23.6f32 / 2.31f32;
        let measurement_24v = pa4_millivolts * calib_24v_divider;

        info!(
            "PA4: {} V -> +24V = {} V",
            pa4_millivolts / 1000f32,
            measurement_24v / 1000f32
        );
    }
}
