//! The scene bar, material selector and parameter editor use normal controls.
//! The lab supplies the moving optical planes, labels and gamepad cues.
use super::model::{Hit, KNOB, Lab};
use glass_lab::{
    Profile, SegmentedMotion,
    controls::{Event, SegmentedControl, Slider, Surface},
    optics::{Rect, Vec2},
    ui::{Node, Phase, Ui, Value},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
enum Field {
    Scene,
    Material,
    Parameter(usize),
}

#[derive(Default)]
pub(super) struct Editor {
    fields: Ui<'static, Field>,
    // Reset and Save respond even when experiment time is frozen.
    buttons: Ui<'static, Hit>,
    cue: Option<usize>,
    geometry: Option<(Rect, usize, Rect, Rect)>,
}

pub(super) const TABS: [(&str, &str, f32); 6] = [
    ("lens", "Линза", 31.),
    ("union", "Слияние", 42.),
    ("menu", "Меню", 31.),
    ("switch", "Тумблер", 43.),
    ("panel", "Панель", 35.),
    ("layers", "Слои", 26.),
];
pub(super) const MODES: [&str; 2] = ["Прозрачный", "Матовый"];
const LABELS: [&str; 6] = [
    TABS[0].1, TABS[1].1, TABS[2].1, TABS[3].1, TABS[4].1, TABS[5].1,
];

impl Editor {
    pub(super) fn cue(&mut self, focus: Option<usize>) {
        let index = focus.filter(|i| (1..=5).contains(i)).map(|i| i - 1);
        if self.cue == index {
            return;
        }
        if let Some(i) = self.cue {
            self.fields.send(Field::Parameter(i), Event::Focus(false));
        }
        if let Some(i) = index {
            self.fields.send(Field::Parameter(i), Event::Focus(true));
        }
        self.cue = index;
    }
    pub(super) fn advance(&mut self, dt: f32) -> bool {
        self.fields.step(dt)
    }
    pub(super) fn feedback(&mut self, dt: f32) -> bool {
        self.buttons.step(dt)
    }
    pub(super) fn button(&self, key: Hit) -> &Surface {
        self.buttons.get(key).expect("editor button")
    }
    pub(super) fn button_event(&mut self, event: Event) -> Option<Hit> {
        self.buttons.input(event);
        self.buttons
            .drain()
            .find_map(|c| (c.phase == Phase::Commit).then_some(c.key))
    }
    pub(super) fn button_pressed(&self) -> bool {
        self.buttons.captured().is_some()
    }
    pub(super) fn slider(&self, i: usize) -> &Slider {
        self.fields.get(Field::Parameter(i)).expect("parameter")
    }
    pub(super) fn select_scene(&mut self, index: usize) {
        self.fields.set_value(Field::Scene, Value::Index(index));
    }
    pub(super) fn profile(&mut self, profile: Profile) {
        self.fields
            .set_value(Field::Material, Value::Index(profile.frosted as usize));
        for (i, v) in Lab::slider_values(profile.material())
            .into_iter()
            .enumerate()
        {
            self.fields.set_value(Field::Parameter(i), Value::Number(v));
        }
        drop(self.fields.drain());
    }
    pub(super) fn set_parameter(&mut self, i: usize, value: f32, frozen: bool) {
        let key = Field::Parameter(i);
        self.fields.set_value(key, Value::Number(value));
        if frozen {
            self.fields.settle(key);
        }
        drop(self.fields.drain());
    }
    pub(super) fn pause(&mut self) {
        for i in 0..5 {
            self.fields.settle(Field::Parameter(i));
        }
    }
    pub(super) fn event(&mut self, hit: Hit, event: Event) -> Option<Value> {
        let field = match hit {
            Hit::Tab(_) => Field::Scene,
            Hit::Mode(_) => Field::Material,
            Hit::Slider(i) => Field::Parameter(i),
            _ => return None,
        };
        self.fields.send(field, event);
        self.fields.drain().find_map(|change| {
            (change.key == field && change.phase == Phase::Commit).then_some(change.value)
        })
    }
}

impl Lab {
    pub(super) fn sync_editor(&mut self) {
        let tabs = self.tab_track();
        let mode = self.mode_track();
        let signature = (tabs.rect, tabs.count, mode.rect, self.material_rail(0));
        if self.editor.geometry == Some(signature) {
            return;
        }
        let strips = [
            Node::new(
                Field::Scene,
                tabs.rect,
                SegmentedControl::new(&LABELS[..tabs.count], self.active).inset(tabs.inset),
            ),
            Node::new(
                Field::Material,
                mode.rect,
                SegmentedControl::new(&MODES, self.profile.frosted as usize).inset(mode.inset),
            ),
        ];
        let values = Self::slider_values(self.profile.material());
        let params = std::array::from_fn::<_, 5, _>(|i| {
            let rail = self.material_rail(i);
            let area = Rect::centered(rail.center(), Vec2::new(rail.width, 36.));
            Node::new(
                Field::Parameter(i),
                area,
                Slider::new(values[i])
                    .direct(true)
                    .thumb_size(KNOB)
                    .track_height(rail.height),
            )
        });
        self.editor
            .fields
            .sync(strips.into_iter().chain(params), false);
        self.editor.buttons.sync(
            [
                Node::new(
                    Hit::Reset,
                    self.layout.reset_bounds(),
                    Surface::flat().circle(),
                ),
                Node::new(Hit::Save, self.layout.save_bounds(), Surface::flat()),
            ],
            false,
        );
        self.editor.geometry = Some(signature);
    }

    pub(super) fn tab(&self) -> &SegmentedMotion {
        self.editor
            .fields
            .get::<SegmentedControl>(Field::Scene)
            .expect("scene strip")
            .motion()
    }
    pub(super) fn mode(&self) -> &SegmentedMotion {
        self.editor
            .fields
            .get::<SegmentedControl>(Field::Material)
            .expect("material strip")
            .motion()
    }
    pub(super) fn preview_profile(&self) -> Profile {
        let mut profile = self.profile;
        if let Some((Hit::Slider(i), _)) = self.drag {
            Self::write_parameter(&mut profile, i, self.editor.slider(i).preview());
        }
        profile
    }
    pub(super) fn write_parameter(profile: &mut Profile, i: usize, v: f32) {
        match i {
            0 => profile.refraction = v,
            1 => profile.depth = 1. + v * 79.,
            2 => profile.frost = v * 40.,
            3 => profile.dispersion = v,
            _ => profile.specular = v,
        }
    }
}
