use super::{Phase, Value};
use crate::{
    controls::*,
    optics::{Rect, Shape},
    routing::Target,
};

// Each widget keeps its existing motion and interaction implementation. The
// enum lets a frame store different control types contiguously, without a
// separate allocation or erased 'static label lifetime per control.
macro_rules! widgets {
    ($($kind:ident($ty:ty)),* $(,)?) => {
        /// A descriptor built by passing a public control to [super::Node::new].
        pub enum Widget<'a> { $($kind($ty)),* }
        $(
        impl<'a> From<$ty> for Widget<'a> {
            fn from(c:$ty)->Self { Self::$kind(c) }
        }
        impl<'a> Component<'a> for $ty {
            fn read<'b>(widget:&'b Widget<'a>)->Option<&'b Self>{
                if let Widget::$kind(c)=widget {Some(c)} else {None}
            }
        }
        )*
        impl Widget<'_> {
            pub(super) fn pressed(&self)->bool {match self { $(Self::$kind(c)=>c.pressed()),* }}
            pub(super) fn enabled(&self)->bool {match self { $(Self::$kind(c)=>c.enabled()),* }}
            pub(super) fn settle(&mut self) {
                match self { $(Self::$kind(c)=>{
                    let reduced=c.reduced_motion();
                    c.set_reduced_motion(true);
                    if !reduced {c.set_reduced_motion(false);}
                }),* }
            }
            pub(super) fn configure(&mut self,enabled:bool,reduced:bool) {
                match self { $(Self::$kind(c)=>{
                    c.set_enabled(enabled);
                    if c.reduced_motion()!=reduced {c.set_reduced_motion(reduced);}
                }),* }
            }
            pub(super) fn step(&mut self,r:Rect,dt:f32)->bool {
                if let Self::Slider(c)=self {return c.step_in(r,dt);}
                match self { $(Self::$kind(c)=>c.step(dt)),* }
            }
            #[cfg(feature="drawing")]
            pub(super) fn paint(&self)->&dyn Paint { match self { $(Self::$kind(c)=>c),* }}
        }
    };
}

/// Typed access to the retained state of a declaration.
pub trait Component<'a>: Sized {
    #[doc(hidden)]
    fn read<'b>(widget: &'b Widget<'a>) -> Option<&'b Self>;
}

widgets! {
    Switch(GlassSwitch), Slider(Slider), Lens(GlassSlider),
    Tile(GlassTile<'a>), Button(GlassButton<'a>), Menu(GlassMenu<'a>),
    Segments(SegmentedControl<'a>), Surface(Surface),
}

impl Widget<'_> {
    pub(super) fn accepts(&self, value: Value) -> bool {
        match (self, value) {
            (Self::Switch(_) | Self::Tile(_), Value::Toggle(_)) => true,
            (Self::Lens(_) | Self::Slider(_), Value::Number(v)) => v.is_finite(),
            (Self::Menu(c), Value::Index(i)) => i < c.choices().len(),
            (Self::Segments(c), Value::Index(i)) => i < c.choices().len(),
            _ => false,
        }
    }

    pub(super) fn set_value(&mut self, value: Value) {
        match (self, value) {
            (Self::Switch(c), Value::Toggle(v)) => c.set_value(v),
            (Self::Tile(c), Value::Toggle(v)) => c.set_value(v),
            (Self::Slider(c), Value::Number(v)) => c.set_value(v),
            (Self::Lens(c), Value::Number(v)) => c.set_value(v),
            (Self::Menu(c), Value::Index(v)) => c.set_value(v),
            (Self::Segments(c), Value::Index(v)) => c.set_value(v),
            _ => unreachable!("validated widget value"),
        }
    }

    pub(super) fn value(&self, preview: bool) -> Value {
        macro_rules! read {
            ($w:expr) => {
                if preview { $w.preview() } else { $w.value() }
            };
        }
        match self {
            Self::Switch(c) => Value::Toggle(read!(c)),
            Self::Tile(c) => Value::Toggle(read!(c)),
            Self::Menu(c) => Value::Index(read!(c)),
            Self::Segments(c) => Value::Index(read!(c)),
            Self::Slider(c) => Value::Number(read!(c)),
            Self::Lens(c) => Value::Number(read!(c)),
            Self::Surface(_) | Self::Button(_) => Value::Action,
        }
    }

    pub(super) fn target<K: Copy>(&self, key: K, r: Rect) -> Target<K> {
        let t = Target::new(key, r);
        match self {
            Self::Switch(c) => t.shape(Shape::Capsule).lens(c.thumb(r)),
            Self::Slider(c) => t.lens(c.thumb(r)),
            Self::Lens(c) => t.lens(c.thumb(r)),
            Self::Tile(_) => t.shape(Shape::Capsule).click(),
            Self::Button(c) => t.shape(c.hit_shape()).click(),
            Self::Surface(c) => Target::new(key, c.bounds(r)).shape(c.hit_shape()).click(),
            Self::Menu(_) => t.click(),
            Self::Segments(c) => t.shape(Shape::Capsule).lens(c.track(r).lens(c.motion())),
        }
    }

    pub(super) fn empty(&self) -> bool {
        match self {
            Self::Menu(c) => c.choices().is_empty(),
            Self::Segments(c) => c.choices().is_empty(),
            _ => false,
        }
    }
    pub(super) fn model_changed(&self, next: &Self) -> bool {
        self.value(false) != next.value(false)
            || match (self, next) {
                (Self::Slider(a), Self::Slider(b)) => !a.same_range(b),
                (Self::Lens(a), Self::Lens(b)) => !a.same_range(b),
                (Self::Menu(a), Self::Menu(b)) => a.choices() != b.choices(),
                (Self::Segments(a), Self::Segments(b)) => a.choices() != b.choices(),
                _ => false,
            }
    }
    pub(super) fn reconcile(&mut self, next: Self, changed: bool) {
        macro_rules! bind {
            ($prev:expr,$new:expr) => {{
                let value = $new.value();
                $prev.restyle($new);
                if changed {
                    $prev.set_value(value);
                }
            }};
        }
        match (self, next) {
            (Self::Switch(a), Self::Switch(b)) => bind!(a, b),
            (Self::Tile(a), Self::Tile(b)) => bind!(a, b),
            (Self::Slider(a), Self::Slider(b)) => bind!(a, b),
            (Self::Lens(a), Self::Lens(b)) => bind!(a, b),
            (Self::Menu(a), Self::Menu(b)) => bind!(a, b),
            (Self::Segments(a), Self::Segments(b)) => bind!(a, b),
            (Self::Button(a), Self::Button(b)) => a.restyle(b),
            (Self::Surface(a), Self::Surface(b)) => a.restyle(b),
            (old, new) => *old = new,
        }
    }

    pub(super) fn event(&mut self, r: Rect, e: Event) -> Option<(Phase, Value)> {
        let pressed = self.pressed();
        let before = self.value(true);
        let committed = match self {
            Self::Switch(c) => c.interact(r, e).map(Value::Toggle),
            Self::Tile(c) => c.interact(r, e).map(Value::Toggle),
            Self::Menu(c) => c.interact(r, e).map(Value::Index),
            Self::Segments(c) => c.interact(r, e).map(Value::Index),
            Self::Slider(c) => c.interact(r, e).map(Value::Number),
            Self::Lens(c) => c.interact(r, e).map(Value::Number),
            Self::Button(c) => c.interact(r, e).map(|_| Value::Action),
            Self::Surface(c) => c.interact(r, e).map(|_| Value::Action),
        };
        if let Some(value) = committed {
            return Some((Phase::Commit, value));
        }
        let value = self.value(true);
        let cancelled = matches!(e, Event::Cancel | Event::Focus(false))
            && (pressed || before != self.value(false));
        if cancelled || (pressed && matches!(e, Event::Release(_)) && before != value) {
            Some((Phase::Cancel, self.value(false)))
        } else if before != value {
            Some((Phase::Preview, value))
        } else {
            None
        }
    }
}
