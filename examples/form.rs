//! A bound form without a device or window.
//! cargo run --release --no-default-features --example form
use glass_lab::{controls::Event, layout::Key, optics::Rect, ui::Form};

#[derive(Default)]
struct Settings {
    wifi: bool,
    bluetooth: bool,
    volume: f32,
}

fn settings(form: &mut Form<'static>, model: &mut Settings) -> bool {
    form.build(Rect::new(0., 0., 560., 320.), false, |ui| {
        ui.row(|ui| {
            ui.toggle("Wi-Fi", &mut model.wifi);
            ui.toggle("Bluetooth", &mut model.bluetooth);
        })
        .gap(24.);
        ui.slider("Volume", &mut model.volume)
            .range(0.0..=100.)
            .increment(1.);
        ui.id("save").button("Save profile").fit().clicked()
    })
}

fn main() {
    let mut model = Settings::default();
    let mut form = Form::default();
    assert!(!settings(&mut form, &mut model));
    assert!(form.input(Event::Activate));
    settings(&mut form, &mut model);
    assert!(model.wifi);
    form.ui.focus(Some(Key::ROOT.child("save")));
    if form.input(Event::Activate) && settings(&mut form, &mut model) {
        println!("Saved Wi-Fi = {}, volume = {}%", model.wifi, model.volume);
    }
    assert!(!settings(&mut form, &mut model));
}
