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
