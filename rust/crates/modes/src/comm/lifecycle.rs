//! Mode-side dialogue lifecycle routing.

use super::{
    live,
    locdata::{session_view, SessionData},
    races, Comm,
};
use races::descriptor::CommDescriptor;
use uqm_engine::{battle::Cx, observe::Io, StoryKey};

trait LiveScript {
    fn definition(&self, cx: &Cx<'_>) -> CommDescriptor;
    fn initialize(&self, comm: &mut Comm, cx: &mut Cx<'_>, definition: &mut CommDescriptor);
    fn intro(&self, comm: &mut Comm, cx: &mut Cx<'_>);
    fn post(&self, comm: &mut Comm, cx: &mut Cx<'_>);
}

trait LiveHandler {
    fn script(&self) -> DialogueKind;
    fn respond(&self, comm: &mut Comm, cx: &mut Cx<'_>, io: &mut Io<'_>, phrase: u16);
}

// Only the starbase sale reads input while it responds.
macro_rules! respond {
    (starbas, $comm:ident, $cx:ident, $io:ident, $handler:expr, $phrase:ident) => {
        live::starbas::respond($comm, $cx, $io, $handler, $phrase)
    };
    ($module:ident, $comm:ident, $cx:ident, $io:ident, $handler:expr, $phrase:ident) => {
        live::$module::respond($comm, $cx, $handler, $phrase)
    };
}

// One registration per authored script. These are exhaustive matches, not
// ordinal lookups or per-session callback tables.
macro_rules! scripts {
    ($( $kind:ident => $module:ident, $definition:expr $(, $post:ident)?; )+) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum DialogueKind { $($kind),+ }

        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum Handler { $($kind(races::$module::Handler)),+ }

        mod registered {
            use super::*;

            $(pub(super) struct $kind;

            impl LiveScript for $kind {
                fn definition(&self, cx: &Cx<'_>) -> CommDescriptor {
                    ($definition)(cx)
                }

                fn initialize(&self, comm: &mut Comm, cx: &mut Cx<'_>, definition: &mut CommDescriptor) {
                    live::$module::initialize(comm, cx, definition);
                }

                fn intro(&self, comm: &mut Comm, cx: &mut Cx<'_>) {
                    live::$module::intro(comm, cx);
                }

                fn post(&self, _comm: &mut Comm, _cx: &mut Cx<'_>) {
                    $(live::$module::$post(_comm, _cx);)?
                }
            })+
        }

        $(impl From<races::$module::Handler> for Handler {
            fn from(handler: races::$module::Handler) -> Self { Self::$kind(handler) }
        }

        impl LiveHandler for races::$module::Handler {
            fn script(&self) -> DialogueKind {
                DialogueKind::$kind
            }

            fn respond(&self, comm: &mut Comm, cx: &mut Cx<'_>, _io: &mut Io<'_>, phrase: u16) {
                respond!($module, comm, cx, _io, *self, phrase);
            }
        })+

        impl DialogueKind {
            #[cfg(test)]
            pub(crate) const ALL: &'static [Self] = &[$(Self::$kind),+];

            fn live(self) -> &'static dyn LiveScript {
                match self { $(Self::$kind => &registered::$kind),+ }
            }

            fn definition(self, cx: &Cx<'_>) -> CommDescriptor {
                self.live().definition(cx)
            }

            fn initialize(self, comm: &mut Comm, cx: &mut Cx<'_>, definition: &mut CommDescriptor) {
                self.live().initialize(comm, cx, definition);
            }

            pub(super) fn intro(self, comm: &mut Comm, cx: &mut Cx<'_>) {
                self.live().intro(comm, cx);
            }

            pub(super) fn post(self, comm: &mut Comm, cx: &mut Cx<'_>) {
                self.live().post(comm, cx);
            }
        }

        impl Handler {
            fn live(&self) -> &dyn LiveHandler {
                match self { $(Self::$kind(handler) => handler),+ }
            }

            pub(crate) fn script(self) -> DialogueKind {
                self.live().script()
            }

            pub(crate) fn dispatch(self, comm: &mut Comm, cx: &mut Cx<'_>, io: &mut Io<'_>, phrase: u16) {
                let live = self.live();
                assert_eq!(comm.data.script(), Some(live.script()), "response belongs to a different dialogue script");
                live.respond(comm, cx, io, phrase);
            }
        }
    };
}

scripts! {
    Blackur => blackur, |cx: &Cx<'_>| races::blackur::descriptor::descriptor(cx.screen_dimensions().0);
    Chmmr => chmmr, |_: &Cx<'_>| races::chmmr::descriptor::descriptor(), post;
    Yehat => yehat, |cx: &Cx<'_>| races::yehat::descriptor::descriptor(cx.screen_dimensions().0);
    Umgah => umgah, |_: &Cx<'_>| races::umgah::descriptor::descriptor(), post;
    Mycon => mycon, |_: &Cx<'_>| races::mycon::descriptor::descriptor(), post;
    Talkpet => talkpet, |_: &Cx<'_>| races::talkpet::descriptor::descriptor(), post;
    Utwig => utwig, |_: &Cx<'_>| races::utwig::descriptor::descriptor();
    Druuge => druuge, |_: &Cx<'_>| races::druuge::descriptor::descriptor(), post;
    Syreen => syreen, |_: &Cx<'_>| races::syreen::descriptor::descriptor(), post;
    Orz => orz, |_: &Cx<'_>| races::orz::descriptor::descriptor(), post;
    Spahome => spahome, |cx: &Cx<'_>| races::spahome::descriptor::descriptor(cx.screen_dimensions().0), post;
    Ilwrath => ilwrath, |_: &Cx<'_>| races::ilwrath::descriptor::descriptor(), post;
    Starbas => starbas, |_: &Cx<'_>| races::starbas::descriptor::descriptor(), post;
    Slyhome => slyhome, |cx: &Cx<'_>| races::slyhome::descriptor::descriptor(cx.screen_dimensions().0);
    Arilou => arilou, |_: &Cx<'_>| races::arilou::descriptor::descriptor(), post;
    Supox => supox, |_: &Cx<'_>| races::supox::descriptor::descriptor();
    Shofixt => shofixt, |cx: &Cx<'_>| races::shofixt::descriptor::descriptor(cx.screen_dimensions().0);
    Pkunk => pkunk, |_: &Cx<'_>| races::pkunk::descriptor::descriptor(), post;
    Rebel => rebel, |cx: &Cx<'_>| races::rebel::descriptor::descriptor(cx.screen_dimensions().0);
    Slyland => slyland, |cx: &Cx<'_>| races::slyland::descriptor::descriptor(cx.screen_dimensions().0);
    Vux => vux, |cx: &Cx<'_>| races::vux::descriptor::descriptor(cx.screen_dimensions().0);
    Melnorm => melnorm, |_: &Cx<'_>| races::melnorm::descriptor::descriptor(), post;
    Zoqfot => zoqfot, |_: &Cx<'_>| races::zoqfot::descriptor::descriptor();
    Comandr => comandr, |cx: &Cx<'_>| {
            let mut desc = races::comandr::descriptor::descriptor();
            races::comandr::configure(
                &mut desc,
                cx.world.story_state(StoryKey::RADIOACTIVES_PROVIDED) != 0,
            );
            desc
        };
    Urquan => urquan, |cx: &Cx<'_>| races::urquan::descriptor::descriptor(cx.screen_dimensions().0), post;
    Thradd => thradd, |_: &Cx<'_>| races::thradd::descriptor::descriptor(), post;
    Spathi => spathi, |_: &Cx<'_>| races::spathi::descriptor::descriptor(), post;
}

pub(super) fn initialize(comm: &mut Comm, kind: DialogueKind, cx: &mut Cx<'_>) {
    let data = if kind == DialogueKind::Comandr {
        // The first Commander pass configures content without executing the script.
        SessionData::new(kind.definition(cx))
    } else {
        session(comm, cx, kind)
    };
    comm.set_comm_data(session_view(&data));
}

pub(super) fn session(comm: &mut Comm, cx: &mut Cx<'_>, kind: DialogueKind) -> SessionData {
    let mut definition = kind.definition(cx);
    kind.initialize(comm, cx, &mut definition);
    SessionData::authored(definition, kind)
}

#[cfg(test)]
mod tests;
