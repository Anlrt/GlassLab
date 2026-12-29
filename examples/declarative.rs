//! A complete host loop without a window, GPU or fonts.
//! cargo run --example declarative --no-default-features
use glass_lab::{
    controls::{Event, GlassButton, GlassSwitch, Slider},
    layout::{Item, Key, Layout, Length},
    optics::Rect,
    routing::{Direction, Source},
    ui::{Phase, Ui, Value},
};

#[derive(Default)]
struct Player {
    muted: bool,
    volume: f32,
}

fn describe(ui: &mut Ui<'static>, player: &Player) {
    ui.build(Rect::new(0., 0., 420., 104.), false, |screen| {
        let [audio, reset] = screen.place(
            Layout::column().gap(12.),
            [
                Item::new("audio"),
                Item::new("reset").height(Length::fixed(46.)),
            ],
        );
        screen.group(audio, |row| {
            let [mute, volume] = row.place(
                Layout::row().gap(12.),
                [
                    Item::new("mute").width(Length::fixed(96.)),
                    Item::new("volume"),
                ],
            );
            row.add(mute, GlassSwitch::new(player.muted));
            row.add(volume, Slider::new(player.volume).increment(0.1));
        });
        screen.add(reset, GlassButton::new("Reset"));
    });
}

fn main() {
    let mut player = Player::default();
    let mut ui = Ui::default();
    let audio = Key::ROOT.child("audio");
    describe(&mut ui, &player);
    ui.navigate(Direction::Next, Source::Keyboard);
    ui.action(Event::Activate, Source::Keyboard, false);
    ui.navigate(Direction::Next, Source::Keyboard);
    ui.action(Event::Step(1), Source::Keyboard, false);
    for change in ui.drain().filter(|c| c.phase == Phase::Commit) {
        match change.value {
            Value::Toggle(on) if change.key == audio.child("mute") => player.muted = on,
            Value::Number(v) if change.key == audio.child("volume") => player.volume = v,
            Value::Action if change.key == Key::ROOT.child("reset") => player = Player::default(),
            _ => {}
        }
    }
    describe(&mut ui, &player);
    assert!(player.muted && player.volume == 0.1);
    assert_eq!(ui.drain().count(), 0);
    for _ in 0..180 {
        if !ui.step(1. / 60.) {
            break;
        }
    }
    assert!(!ui.step(1. / 60.));
    println!(
        "Muted = {}, volume = {:.0}%",
        player.muted,
        player.volume * 100.
    );
}
