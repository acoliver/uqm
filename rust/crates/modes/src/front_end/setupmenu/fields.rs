//! Named setup values. Table offsets are needed only for shipped labels.
use std::ops::{Index, IndexMut};

macro_rules! fields {
    ($key:ident, $values:ident, $($variant:ident => $field:ident),+ $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub(super) enum $key { $($variant),+ }
        impl $key {
            pub(super) const fn text_index(self) -> usize { self as usize }
        }
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
        pub(super) struct $values<T> { $(pub(super) $field: T),+ }
        impl<T> $values<T> {
            pub(super) fn from_fn(mut value: impl FnMut($key) -> T) -> Self {
                Self { $($field: value($key::$variant)),+ }
            }
        }
        impl<T> Index<$key> for $values<T> {
            type Output = T;
            fn index(&self, key: $key) -> &T {
                match key { $($key::$variant => &self.$field),+ }
            }
        }
        impl<T> IndexMut<$key> for $values<T> {
            fn index_mut(&mut self, key: $key) -> &mut T {
                match key { $($key::$variant => &mut self.$field),+ }
            }
        }
    };
}

fields!(Choice, Choices,
    Res => res,
    Driver => driver,
    Scaler => scaler,
    Scanlines => scanlines,
    Menu => menu,
    Text => text,
    Cscan => cscan,
    Scroll => scroll,
    Subtitles => subtitles,
    Music3Do => music3do,
    Fullscreen => fullscreen,
    Intro => intro,
    Fps => fps,
    Meleezoom => meleezoom,
    Stereo => stereo,
    Adriver => adriver,
    Aquality => aquality,
    Shield => shield,
    Player1 => player1,
    Player2 => player2,
    EditTemplate => edit_template,
    Musicremix => musicremix,
    Speech => speech,
    Keepaspect => keepaspect,
);

fields!(Slider, Sliders,
    Musicvol => musicvol,
    Sfxvol => sfxvol,
    Speechvol => speechvol,
    Gamma => gamma,
);
