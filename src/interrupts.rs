use embassy_stm32::bind_interrupts;

bind_interrupts!(pub struct Irqs {
    USART1 => embassy_stm32::usart::InterruptHandler<embassy_stm32::peripherals::USART1>;
    ADC1_2 => embassy_stm32::adc::InterruptHandler<embassy_stm32::peripherals::ADC2>;
});
