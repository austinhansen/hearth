//! Jellyseerr: the Overseerr API (see `overseerr.rs`). Ported from Homarr's
//! jellyseerr/jellyseerr-integration.ts, which only changes what availability codes 6
//! ("blacklisted") and 7 ("deleted") mean; `overseerr::availability` handles that by kind.

use crate::integrations::Registry;

pub fn register(r: &mut Registry) {
    super::overseerr::register_kind(r, "jellyseerr");
}
