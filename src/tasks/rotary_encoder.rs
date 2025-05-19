use defmt::*;
use embassy_stm32::{
    exti::ExtiInput,
    gpio::{Input, Level, Pull},
    peripherals,
};
use embassy_time::{Duration, Ticker};

use crate::{
    debounce::DebouncedExtiInput,
    tasks::main::{MAIN_TASK_MESSAGES, MainTaskMessage},
};

#[derive(defmt::Format)]
pub enum Direction {
    Clockwise,
    CounterClockwise,
}

#[embassy_executor::task]
pub async fn rotary_encoder_task(
    pc0: peripherals::PC0,
    pc1: peripherals::PC1,
    pc2: peripherals::PC2,
    exti2: peripherals::EXTI2,
) {
    let a = Input::new(pc0, Pull::None);
    let b = Input::new(pc1, Pull::None);
    let btn = ExtiInput::new(pc2, exti2, Pull::None);
    let mut btn_debounced = DebouncedExtiInput::new(btn, Duration::from_millis(10));
    let mut btn_level = btn_debounced.get_level();

    let mut ticker = Ticker::every(Duration::from_millis(1));
    let mut a_level = a.get_level();
    let mut b_level = b.get_level();

    loop {
        let new_a_level = a.get_level();
        let new_b_level = b.get_level();
        let new_btn_level = btn_debounced.get_level();

        if btn_level == Level::High && new_btn_level == Level::Low {
            info!("Rotary encoder button pressed");
            MAIN_TASK_MESSAGES
                .send(MainTaskMessage::RotaryEncoderButtonPressed)
                .await;
        }
        if btn_level == Level::Low && new_btn_level == Level::High {
            info!("Rotary encoder button released");
            MAIN_TASK_MESSAGES
                .send(MainTaskMessage::RotaryEncoderButtonReleased)
                .await;
        }

        let a_falling_edge = a_level == Level::High && new_a_level == Level::Low;
        let b_falling_edge = b_level == Level::High && new_b_level == Level::Low;
        // CW: A goes low, while B is high
        // CCW: B goes low, while A is high
        if a_falling_edge && b_level == Level::High {
            info!("Rotary Encoder: CW ⭮");
            MAIN_TASK_MESSAGES
                .send(MainTaskMessage::RotaryEncoderTurned {
                    direction: Direction::Clockwise,
                })
                .await;
        } else if b_falling_edge && a_level == Level::High {
            info!("Rotary Encoder: CCW ⭯");
            MAIN_TASK_MESSAGES
                .send(MainTaskMessage::RotaryEncoderTurned {
                    direction: Direction::CounterClockwise,
                })
                .await;
        }

        a_level = new_a_level;
        b_level = new_b_level;
        btn_level = new_btn_level;

        ticker.next().await;
    }
}
