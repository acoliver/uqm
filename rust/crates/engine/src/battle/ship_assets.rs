//! Resource ownership follows a descriptor through attachment and detachment.
use crate::battle::{frames::FrameArray, record::*, RaceDesc};
use crate::graphics::drawable::{FrameId, LoadedDrawable};
use crate::strings::owned_table::LoadedTextTable;

#[derive(Debug)]
pub struct ShipAssets {
    /// The renderer the frames below were loaded into.
    renderer: crate::graphics::renderer::Renderer,
    catalog: CatalogAssets,
    combat: CombatAssets,
}

/// What a battle descriptor loads after its catalog assets: ship, weapon and
/// special animations (held in release order), the captain, the victory ditty
/// and the ship sounds.
#[derive(Debug, Default)]
struct CombatAssets {
    animations: [FrameArray; 3],
    captain: FrameId,
    victory: Option<crate::sound::resource_types::LoadedMusic>,
    sounds: Option<crate::sound::owned_bank::LoadedSoundBank>,
}

#[derive(Default)]
struct CatalogAssets {
    // Release authority follows melee icon, icons, then strings, including on campaign teardown.
    melee_icon: Option<LoadedDrawable>,
    icons: Option<LoadedDrawable>,
    strings: Option<LoadedTextTable>,
}

impl std::fmt::Debug for CatalogAssets {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CatalogAssets")
            .field(
                "melee_icon",
                &self.melee_icon.as_ref().map(LoadedDrawable::first_frame),
            )
            .field(
                "icons",
                &self.icons.as_ref().map(LoadedDrawable::first_frame),
            )
            .field("strings", &self.strings)
            .finish()
    }
}

/// The probe's loaded resources outlive its descriptor and belong to one campaign.
#[derive(Debug)]
pub struct CampaignProbeAssets {
    _catalog: CatalogAssets,
}

fn icon_frame(owner: &Option<LoadedDrawable>) -> FrameId {
    owner
        .as_ref()
        .map_or(FrameId::NULL, LoadedDrawable::first_frame)
}

impl RaceDesc {
    pub fn label(&self, index: u16) -> (&std::ffi::CStr, u16) {
        self.raw.label(index)
    }

    pub fn picker_resources(&self) -> crate::battle::link_queue::ShipPickerResources {
        let assets = self
            .raw
            .assets
            .as_ref()
            .unwrap_or_else(|| panic!("picker resources require loaded assets"));
        crate::battle::link_queue::ShipPickerResources::new(
            assets
                .catalog
                .strings
                .as_ref()
                .and_then(|table| table.entry(0)),
            crate::battle::frames::FrameSelection::retain(
                &assets.renderer,
                icon_frame(&assets.catalog.icons),
            ),
        )
    }
}

impl RaceDescriptor {
    pub fn label(&self, index: u16) -> (&std::ffi::CStr, u16) {
        self.assets
            .as_ref()
            .unwrap_or_else(|| panic!("ship labels require loaded assets"))
            .catalog
            .strings
            .as_ref()
            .map_or((c"", 0), |table| table.label(index))
    }
    /// Give a fixture descriptor `count` silent sounds, the first current.
    #[cfg(any(test, feature = "test-support"))]
    pub fn install_sound_fixture(&mut self, count: usize) {
        let bank = crate::sound::owned_bank::LoadedSoundBank::from_samples(
            (0..count)
                .map(|_| crate::sound::sample::DecodedSample::default())
                .collect(),
        );
        self.ship_data.ship_sounds = Some(bank.entry_ref(0));
        self.assets
            .get_or_insert_with(|| {
                Box::new(ShipAssets {
                    renderer: crate::graphics::renderer::Renderer::new(),
                    catalog: CatalogAssets::default(),
                    combat: CombatAssets::default(),
                })
            })
            .combat
            .sounds = Some(bank);
    }
    pub fn sound_bank(&self) -> Option<&crate::sound::owned_bank::LoadedSoundBank> {
        self.assets
            .as_ref()
            .and_then(|assets| assets.combat.sounds.as_ref())
    }

    pub fn victory_music(&self) -> Option<&crate::sound::resource_types::LoadedMusic> {
        self.assets
            .as_ref()
            .and_then(|assets| assets.combat.victory.as_ref())
    }
    pub fn take_captain_background(&mut self) -> FrameId {
        let assets = self
            .assets
            .as_mut()
            .unwrap_or_else(|| panic!("captain release requires loaded ship assets"));
        self.ship_data.captain_control.background = FrameId::NULL;
        std::mem::replace(&mut assets.combat.captain, FrameId::NULL)
    }
}

fn load_animation_set(
    renderer: &crate::graphics::renderer::Renderer,
    content: &crate::resource::Content,
    trace: &Sink,
    keys: [Option<&'static std::ffi::CStr>; 3],
) -> Result<Option<FrameArray>, crate::resource::AssetLoadError> {
    let mut raw = [FrameId::NULL; 3];
    match load_animation(renderer, content, trace, &mut raw, keys, "animation") {
        Ok(true) => {}
        result => {
            free_image(renderer, trace, &mut raw, "animation");
            return result.map(|_| None);
        }
    }
    let array = FrameArray::from_native(renderer, raw);
    array.observe(trace, "animation");
    Ok(Some(array))
}

impl RaceDesc {
    /// Load the catalog assets, then the combat assets for `battle`. Whatever
    /// loaded is attached before this returns, so a failed load is released
    /// by the descriptor's owner.
    pub fn initialize_assets(
        &mut self,
        renderer: &crate::graphics::renderer::Renderer,
        content: &crate::resource::Content,
        trace: &Sink,
        battle: bool,
    ) -> Result<bool, crate::resource::AssetLoadError> {
        let catalog = self.initialize_catalog(renderer, content);
        let mut combat = CombatAssets::default();
        let loaded = if battle {
            self.initialize_combat(renderer, content, trace, &mut combat)
        } else {
            Ok(true)
        };
        self.raw.assets = Some(Box::new(ShipAssets {
            renderer: renderer.clone(),
            catalog,
            combat,
        }));
        loaded
    }

    fn initialize_catalog(
        &mut self,
        renderer: &crate::graphics::renderer::Renderer,
        content: &crate::resource::Content,
    ) -> CatalogAssets {
        let resources = &self.raw.resources;
        let icons = resources
            .icons
            .and_then(|key| LoadedDrawable::load(renderer, content, key).ok());
        let melee_icon = resources
            .melee_icon
            .and_then(|key| LoadedDrawable::load(renderer, content, key).ok());
        let strings = resources
            .strings
            .and_then(|key| LoadedTextTable::load(content, key).ok());
        let info = &mut self.raw.stats.ship_info;
        info.icons = icon_frame(&icons);
        info.melee_icon = icon_frame(&melee_icon);
        info.race_strings = strings.as_ref().map(|table| table.entry_ref(0));
        CatalogAssets {
            melee_icon,
            icons,
            strings,
        }
    }

    fn initialize_combat(
        &mut self,
        renderer: &crate::graphics::renderer::Renderer,
        content: &crate::resource::Content,
        trace: &Sink,
        combat: &mut CombatAssets,
    ) -> Result<bool, crate::resource::AssetLoadError> {
        let resources = self.raw.resources;
        let data = &mut self.raw.ship_data;
        let Some(ship) = load_animation_set(renderer, content, trace, resources.ship)? else {
            return Ok(false);
        };
        data.ship = ship.clone();
        combat.animations[2] = ship;
        for (keys, view, owner) in [
            (resources.weapon, &mut data.weapon, 1),
            (resources.special, &mut data.special, 0),
        ] {
            if keys[0].is_some() {
                let Some(loaded) = load_animation_set(renderer, content, trace, keys)? else {
                    return Ok(false);
                };
                *view = loaded.clone();
                combat.animations[owner] = loaded;
            }
        }
        self.initialize_captain_and_audio(renderer, content, combat)?;
        Ok(true)
    }

    fn initialize_captain_and_audio(
        &mut self,
        renderer: &crate::graphics::renderer::Renderer,
        content: &crate::resource::Content,
        combat: &mut CombatAssets,
    ) -> Result<(), crate::resource::AssetLoadError> {
        let resources = self.raw.resources;
        let data = &mut self.raw.ship_data;
        if let Some(key) = resources.captain {
            combat.captain = crate::battle::frames::load_graphic(renderer, content, key)?;
            data.captain_control.background = combat.captain;
        }
        if let Some(key) = resources.victory {
            let music = combat
                .victory
                .insert(crate::sound::resource_types::LoadedMusic::load(
                    content, key,
                )?);
            data.victory_ditty = music.identity().cast();
        }
        if let Some(key) = resources.sounds {
            let bank = combat
                .sounds
                .insert(crate::sound::owned_bank::LoadedSoundBank::load(
                    content, key,
                )?);
            data.ship_sounds = Some(bank.entry_ref(0));
        }
        Ok(())
    }

    pub fn unload(mut self, world: &mut crate::World, trace: &Sink, battle: bool) {
        self.cleanup(world);
        trace.record(|| Event::ResourcesFree {
            descriptor: self.address(),
            icons: true,
            battle,
        });
        if let Some(assets) = self.raw.assets.take() {
            assets.release(trace, battle);
        }
    }

    pub fn into_campaign_probe(
        mut self,
        world: &mut crate::World,
        trace: &Sink,
    ) -> CampaignProbeAssets {
        self.cleanup(world);
        trace.record(|| Event::ResourcesFree {
            descriptor: self.address(),
            icons: false,
            battle: false,
        });
        let assets = self
            .raw
            .assets
            .take()
            .unwrap_or_else(|| panic!("campaign probe requires loaded assets"));
        assert!(
            assets.combat.is_empty(),
            "campaign probe must be loaded without battle resources"
        );
        CampaignProbeAssets {
            _catalog: assets.catalog,
        }
    }

    /// The loaded ship name the catalog orders by, absent when the strings
    /// did not load or have no name entry.
    pub fn catalog_name(&self) -> Option<&[u8]> {
        let assets = self
            .raw
            .assets
            .as_ref()
            .unwrap_or_else(|| panic!("catalog descriptor has no loaded assets"));
        assets
            .catalog
            .strings
            .as_ref()
            .and_then(|table| table.text(2))
            .map(std::ffi::CStr::to_bytes)
    }
}

impl ShipAssets {
    fn release(self, trace: &Sink, battle: bool) {
        if battle {
            self.combat.release(&self.renderer, trace);
        }
        drop(self.catalog);
    }
}

impl CombatAssets {
    fn release(self, renderer: &crate::graphics::renderer::Renderer, trace: &Sink) {
        for array in &self.animations {
            let mut raw = array.views().map(|frame| frame.raw());
            free_image(renderer, trace, &mut raw, "animation");
            array.retire_views(trace);
        }
        drop(LoadedDrawable::from_frame(renderer, self.captain));
        drop(self.victory);
        drop(self.sounds);
    }

    fn is_empty(&self) -> bool {
        self.animations.iter().all(FrameArray::is_absent)
            && self.captain.is_null()
            && self.victory.is_none()
            && self.sounds.is_none()
    }
}

use crate::battle::frames::{free_image, load_animation};
use crate::collections::observation::{Event, Sink};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn campaign_owner_releases_melee_then_icons_and_keeps_retained_readers_alive() {
        let trace = Sink::recording();
        let renderer = crate::graphics::renderer::Renderer::new();
        renderer.install_trace(trace.clone());
        let melee_icon = LoadedDrawable::create(&renderer, 2, 0, 0, 1).unwrap();
        let icons = LoadedDrawable::create(&renderer, 2, 0, 0, 2).unwrap();
        let melee = melee_icon.lease();
        let icon_frames = icons.lease();
        let allocated: Vec<_> = trace
            .drain()
            .into_iter()
            .filter_map(|event| match event {
                Event::Drawable(address) => Some(address),
                _ => None,
            })
            .collect();
        assert_eq!(allocated.len(), 2);
        let strings = LoadedTextTable::fixture(vec![b"probe\0".to_vec()]);
        let retained_text = strings.entry(0).unwrap();
        let mut descriptor = RaceDesc::empty();
        descriptor.raw.assets = Some(Box::new(ShipAssets {
            renderer: renderer.clone(),
            catalog: CatalogAssets {
                melee_icon: Some(melee_icon),
                icons: Some(icons),
                strings: Some(strings),
            },
            combat: CombatAssets::default(),
        }));
        let picker = descriptor.picker_resources();
        let assets = descriptor.raw.assets.take().unwrap();
        let mut world = crate::World::new();
        let mut other = crate::World::new();
        world.retain_campaign_probe(CampaignProbeAssets {
            _catalog: assets.catalog,
        });
        drop(descriptor);
        world.reset_game_data();
        other.release_campaign_probe();
        assert!(trace.drain().is_empty());
        world.release_campaign_probe();
        let released: Vec<_> = trace
            .drain()
            .into_iter()
            .filter_map(|event| match event {
                Event::DrawableFree(address) => Some(address),
                _ => None,
            })
            .collect();
        assert_eq!(released, allocated);
        assert_eq!(retained_text.current_label(), (c"probe", 5));
        assert_eq!(
            picker.strings.as_ref().unwrap().current_label(),
            (c"probe", 5)
        );
        assert!(melee.frame(0).is_some());
        assert!(icon_frames.frame(1).is_some());
        world.release_campaign_probe();
        assert!(trace.drain().is_empty());
    }

    #[test]
    fn descriptor_labels_borrow_the_owned_table_and_keep_character_bounds() {
        let mut descriptor = RaceDesc::empty();
        let table = LoadedTextTable::fixture(vec![b"Z\xc3\xb6q\0extra\0".to_vec(), vec![0]]);
        let pointer = table.text(0).unwrap().as_ptr();
        descriptor.raw.assets = Some(Box::new(ShipAssets {
            renderer: crate::graphics::renderer::Renderer::new(),
            catalog: CatalogAssets {
                strings: Some(table),
                ..CatalogAssets::default()
            },
            combat: CombatAssets::default(),
        }));
        let (text, count) = descriptor.raw.label(0);
        assert_eq!(text.to_bytes(), "Zöq".as_bytes());
        assert_eq!(count, 3);
        assert_eq!(text.as_ptr(), pointer);
        assert_eq!(descriptor.raw.label(2), (text, count));
        assert_eq!(descriptor.raw.label(1), (c"", 0));
    }

    #[test]
    fn early_captain_release_consumes_captured_authority_not_the_mutable_view() {
        let captain = FrameId::fixture(1 << 16);
        let mut descriptor = RaceDesc::empty();
        descriptor.raw.assets = Some(Box::new(ShipAssets {
            renderer: crate::graphics::renderer::Renderer::new(),
            catalog: CatalogAssets::default(),
            combat: CombatAssets {
                captain,
                ..CombatAssets::default()
            },
        }));
        descriptor.raw.ship_data.captain_control.background = FrameId::fixture(1 << 16 | 1);
        assert_eq!(descriptor.raw.take_captain_background(), captain);
        assert!(descriptor
            .raw
            .ship_data
            .captain_control
            .background
            .is_null());
        let assets = descriptor.raw.assets.as_ref().unwrap();
        assert!(assets.combat.is_empty());
        assert!(assets.catalog.icons.is_none());
        assert!(assets.catalog.melee_icon.is_none());
        assert!(assets.catalog.strings.is_none());
        assert!(descriptor.raw.take_captain_background().is_null());
    }
}
