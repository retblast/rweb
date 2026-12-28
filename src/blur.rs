use wayland_client::{
    Connection, Dispatch, QueueHandle, WEnum,
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry,
};
use wayland_protocols::ext::background_effect::v1::client::ext_background_effect_manager_v1::{
    Capability, Event, ExtBackgroundEffectManagerV1,
};

pub const MATERIAL_MANAGER_INTERFACE: &str = "meniscus_material_manager_v1";
pub const EXT_BACKGROUND_EFFECT_INTERFACE: &str = "ext_background_effect_manager_v1";
pub const KWIN_BLUR_INTERFACE: &str = "org_kde_kwin_blur_manager";

/// Pick the highest-priority advertised backend, or `None` when none is
/// advertised. Material-manager presence alone enables the blur flag: there
/// is no generated binding for `meniscus_material_manager_v1` in
/// `wayland-protocols` yet, so rweb cannot bind or negotiate it directly.
fn select_backend<'a>(interfaces: &[&'a str]) -> Option<&'static str> {
    [
        MATERIAL_MANAGER_INTERFACE,
        EXT_BACKGROUND_EFFECT_INTERFACE,
        KWIN_BLUR_INTERFACE,
    ]
    .into_iter()
    .find(|interface| interfaces.contains(interface))
}

struct Monitor {
    tx: async_channel::Sender<bool>,
    name: u32,
    removed: bool,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Monitor {
    fn event(
        state: &mut Self,
        _: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::GlobalRemove { name } = event
            && state.name == name
        {
            state.removed = true;
        }
    }
}

impl Dispatch<ExtBackgroundEffectManagerV1, ()> for Monitor {
    fn event(
        state: &mut Self,
        _: &ExtBackgroundEffectManagerV1,
        event: Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let Event::Capabilities { flags } = event {
            let supported = matches!(flags, WEnum::Value(bits) if bits.contains(Capability::Blur));
            let _ = state.tx.force_send(supported);
        }
    }
}

pub fn monitor(tx: async_channel::Sender<bool>) {
    if std::env::var_os("WAYLAND_SOCKET").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_none()
    {
        return;
    }
    let Ok(connection) = Connection::connect_to_env() else {
        return;
    };
    let Ok((globals, mut queue)) = registry_queue_init::<Monitor>(&connection) else {
        return;
    };
    let Some(interface) = globals.contents().with_list(|list| {
        select_backend(
            &list
                .iter()
                .map(|global| global.interface.as_str())
                .collect::<Vec<_>>(),
        )
    }) else {
        return;
    };
    let Some(global) = globals
        .contents()
        .with_list(|list| list.iter().find(|g| g.interface == interface).cloned())
    else {
        return;
    };
    let mut state = Monitor {
        tx,
        name: global.name,
        removed: false,
    };
    if interface == MATERIAL_MANAGER_INTERFACE {
        // Presence advertises compositor-managed materials. No binding
        // exists yet, so report support and let the render loop end here.
        let _ = state.tx.force_send(true);
        return;
    }
    let _manager = if interface == EXT_BACKGROUND_EFFECT_INTERFACE {
        let Ok(manager) =
            globals.bind::<ExtBackgroundEffectManagerV1, _, _>(&queue.handle(), 1..=1, ())
        else {
            return;
        };
        Some(manager)
    } else {
        let _ = state.tx.force_send(true);
        None
    };
    while !state.removed && !state.tx.is_closed() && queue.blocking_dispatch(&mut state).is_ok() {}
    let _ = state.tx.force_send(false);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_manager_wins_over_others() {
        assert_eq!(
            select_backend(&[
                KWIN_BLUR_INTERFACE,
                EXT_BACKGROUND_EFFECT_INTERFACE,
                MATERIAL_MANAGER_INTERFACE
            ]),
            Some(MATERIAL_MANAGER_INTERFACE)
        );
    }

    #[test]
    fn ext_background_effect_wins_over_kwin() {
        assert_eq!(
            select_backend(&[KWIN_BLUR_INTERFACE, EXT_BACKGROUND_EFFECT_INTERFACE]),
            Some(EXT_BACKGROUND_EFFECT_INTERFACE)
        );
    }

    #[test]
    fn no_advertised_backend_is_none() {
        assert_eq!(select_backend(&[]), None);
        assert_eq!(select_backend(&["wl_compositor"]), None);
    }
}
