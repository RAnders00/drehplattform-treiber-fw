use bstr::BStr;
use defmt::*;
use embassy_executor::SpawnToken;
use embassy_stm32::{
    mode::Async,
    peripherals,
    usart::{Uart, UartRx, UartTx},
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, pipe::Pipe};
use heapless::Vec;

use crate::tasks::scpi::UART_RX_DATA;

use super::scpi::MAX_RX_COMMAND_LENGTH;

pub static UART_TX_DATA: Pipe<CriticalSectionRawMutex, 128> = Pipe::new();

struct UartTxTask {
    tx: UartTx<'static, Async>,
}

impl UartTxTask {
    fn new(tx: UartTx<'static, Async>) -> Self {
        Self { tx }
    }

    async fn run(&mut self) -> ! {
        let mut buf = [0u8; 128];
        loop {
            let num_read = UART_TX_DATA.read(&mut buf).await;
            defmt::info!(
                "UART: Tx {}",
                defmt::Display2Format(BStr::new(&buf[..num_read]))
            );
            if let Err(e) = self.tx.write(&buf[..num_read]).await {
                error!("UART Tx Error: {:?}", e);
            }
        }
    }
}

struct UartRxTask {
    rx: UartRx<'static, Async>,
}

impl UartRxTask {
    fn new(rx: UartRx<'static, Async>) -> Self {
        Self { rx }
    }

    async fn run(&mut self) -> ! {
        let mut discard_current_line = false;

        // How many bytes of data are valid at the start of buf (have been read)
        let mut bytes_in_buf: usize = 0;
        // Buffer we read into
        let mut buf = [0u8; MAX_RX_COMMAND_LENGTH];

        loop {
            // Unwritten part of the buf
            let mut remaining_slice = &mut buf[bytes_in_buf..];
            if remaining_slice.is_empty() {
                // The buffer has filled up completely with no newline received
                // Discard all data and discard all until the next newline
                bytes_in_buf = 0;
                discard_current_line = true;
                remaining_slice = &mut buf[bytes_in_buf..];
            }

            let num_read = match self.rx.read_until_idle(remaining_slice).await {
                Ok(num_read) => num_read,
                Err(e) => {
                    defmt::error!("UART Rx Error: {:?}", e);
                    // This makes no assumption about whether our buffer was
                    // touched in case of an error. On the next loop iteration, we will ask
                    // the UART HAL to write to the same spot in the buffer again, possibly
                    // overwriting the data if some was written on the previous attempt that
                    // resulted in an error. (This is because bytes_in_buf is not touched on error.)
                    continue;
                }
            };
            bytes_in_buf += num_read;
            defmt::debug!(
                "UART Rx: Received something, new buffer: {}",
                core::str::from_utf8(&buf[..bytes_in_buf]).unwrap_or("<not utf-8>")
            );

            if discard_current_line {
                // Wait for newline to exit discard mode
                for (i, &byte) in buf[..bytes_in_buf].iter().enumerate() {
                    if byte == b'\n' || byte == b'\r' {
                        discard_current_line = false;

                        // Discard everything until this index and exit the loop
                        let remaining_range = (i + 1)..bytes_in_buf;
                        bytes_in_buf = remaining_range.len();
                        buf.copy_within(remaining_range, 0);
                        break;
                    }
                }

                if discard_current_line {
                    // Didn't find a newline that exited discard mode. Simply discard all.
                    bytes_in_buf = 0;
                }
            }

            'outer: loop {
                'inner: for (i, &byte) in buf[..bytes_in_buf].iter().enumerate() {
                    // Check for newline (handling \n, \r\n, \r)
                    if !(byte == b'\n' || byte == b'\r') {
                        continue 'inner;
                    }

                    // We have found a newline
                    // Take everything up until this and store it in a new String
                    let maybe_utf8_slice = &buf[..i];
                    if !maybe_utf8_slice.is_empty() {
                        // This branch is not hit if we have \r\n in the string - we will find
                        // an empty string between the \r and \n.

                        let line =
                            Vec::<u8, MAX_RX_COMMAND_LENGTH>::from_slice(maybe_utf8_slice).unwrap();
                        info!("UART: Rx {}", defmt::Display2Format(BStr::new(&line)));
                        UART_RX_DATA.send(line).await;
                    }

                    // Consume the data in the buffer
                    let remaining_range = (i + 1)..bytes_in_buf;
                    bytes_in_buf = remaining_range.len();
                    buf.copy_within(remaining_range, 0);
                    // Try to find more lines in the buffer
                    continue 'outer;
                }

                // If we have reached this, we iterated the whole current buffer
                // without finding a newline, we are done
                break 'outer;
            }
        }
    }
}

#[embassy_executor::task]
async fn uart_tx_task(tx: UartTx<'static, Async>) -> ! {
    UartTxTask::new(tx).run().await
}
#[embassy_executor::task]
async fn uart_rx_task(rx: UartRx<'static, Async>) -> ! {
    UartRxTask::new(rx).run().await
}

pub fn uart_tasks(
    usart1: peripherals::USART1,
    pa10: peripherals::PA10,
    pa9: peripherals::PA9,
    dma1_ch4: peripherals::DMA1_CH4,
    dma1_ch5: peripherals::DMA1_CH5,
) -> (SpawnToken<impl Sized + Send>, SpawnToken<impl Sized + Send>) {
    let mut usart1_config = embassy_stm32::usart::Config::default();
    usart1_config.baudrate = 115_200;
    let usart = Uart::new(
        usart1,
        /*rx=*/ pa10,
        /*tx=*/ pa9,
        crate::interrupts::Irqs,
        /*tx_dma=*/ dma1_ch4,
        /*rx_dma=*/ dma1_ch5,
        usart1_config,
    )
    .unwrap();

    let (tx, rx) = usart.split();

    (uart_tx_task(tx), uart_rx_task(rx))
}
