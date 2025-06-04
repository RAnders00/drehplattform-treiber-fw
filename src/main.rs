#![no_main]
#![no_std]

use cortex_m_rt::entry;
use drehplattform_treiber_fw::tasks::{
    button::{
        enable_btn_input_task, enable_btn_output_task, zero_btn_input_task, zero_btn_output_task,
    },
    gui::gui_task,
    persistence::persistence_task,
    scpi::scpi_task,
    voltage::voltage_monitor_task,
};
use drehplattform_treiber_fw::tasks::{
    lcd_backlight::lcd_backlight_task, motor::motor_task, uart::uart_tasks,
};
use drehplattform_treiber_fw::{
    self as _, // global logger + panicking-behavior + memory layout
    tasks::{main::main_task, rotary_encoder::rotary_encoder_task},
};

use defmt::*;
use embassy_executor::{Executor, InterruptExecutor};
use embassy_stm32::Config;
use embassy_stm32::interrupt;
use embassy_stm32::interrupt::{InterruptExt, Priority};
use embassy_stm32::time::mhz;
use static_cell::StaticCell;

static EXECUTOR_HIGH: InterruptExecutor = InterruptExecutor::new();
static EXECUTOR_MED: InterruptExecutor = InterruptExecutor::new();
static EXECUTOR_LOW: StaticCell<Executor> = StaticCell::new();

#[interrupt]
fn UART4() {
    unsafe { EXECUTOR_HIGH.on_interrupt() }
}

#[interrupt]
fn UART5() {
    unsafe { EXECUTOR_MED.on_interrupt() }
}

#[entry]
fn main() -> ! {
    let mut config = Config::default();
    {
        use embassy_stm32::rcc::*;
        // HSI = High-speed internal RC oscillator (8 MHz).
        // We do not use this as the system clock, but this must still be enabled regardless.
        // Reason: We use the flash, and RM0316 specifies in section 4.2.3:
        // "For program and erase operations on the flash memory (write/erase), the internal RC
        // oscillator (HSI) must be ON."
        config.rcc.hsi = true;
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
        // This makes use of the more precise 8 MHz external clock (HSE) provided by the onboard ST-Link
        // compared to the internal less precise 8 MHz RC oscillator (HSI).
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

    // Source: https://github.com/embassy-rs/embassy/blob/f9f20ae2174cb26d0f8926207d179041cfec2d2e/examples/stm32h7/src/bin/multiprio.rs
    // High-priority executor: UART4, priority level 6
    interrupt::UART4.set_priority(Priority::P6);
    let spawner_high = EXECUTOR_HIGH.start(interrupt::UART4);
    spawner_high.must_spawn(motor_task(p.PA1, p.PB0, p.PA0));

    // Medium-priority executor: UART5, priority level 7
    interrupt::UART5.set_priority(Priority::P7);
    let spawner_med = EXECUTOR_MED.start(interrupt::UART5);
    spawner_med.must_spawn(main_task());
    spawner_med.must_spawn(rotary_encoder_task(p.PC0, p.PC1, p.PC2, p.EXTI2));
    spawner_med.must_spawn(zero_btn_input_task(p.PC3, p.EXTI3));
    spawner_med.must_spawn(zero_btn_output_task(p.PC11));
    spawner_med.must_spawn(enable_btn_input_task(p.PC4, p.EXTI4));
    spawner_med.must_spawn(enable_btn_output_task(p.PC12));
    spawner_med.must_spawn(lcd_backlight_task(p.PA8, p.TIM1));
    let (tx_task, rx_task) = uart_tasks(p.USART1, p.PA10, p.PA9, p.DMA1_CH4, p.DMA1_CH5);
    spawner_med.must_spawn(tx_task);
    spawner_med.must_spawn(rx_task);
    spawner_med.must_spawn(voltage_monitor_task(p.ADC2, p.PA4));
    spawner_med.must_spawn(scpi_task());

    // Low priority executor: runs in thread mode, using WFE/SEV
    let executor_low = EXECUTOR_LOW.init(Executor::new());
    executor_low.run(|spawner_low| {
        spawner_low.must_spawn(gui_task(
            p.PB5, p.PA15, p.PB1, p.PB15, p.PC10, p.SPI3, p.DMA2_CH2,
        ));
        spawner_low.must_spawn(persistence_task(p.FLASH));
    });
}
