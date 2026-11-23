//! Seerr: a fork of Overseerr with a compatible API (see `overseerr.rs`). Ported from
//! Homarr's seerr/seerr-integration.ts, which adds nothing to Overseerr's.

use crate::integrations::Registry;

pub fn register(r: &mut Registry) {
    super::overseerr::register_kind(r, "seerr");
}
