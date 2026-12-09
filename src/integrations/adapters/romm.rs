//! RomM: platforms, ROMs, saves, states, screenshots and library size. Ported from Homarr's
//! stats/providers/romm.ts (no credentials); the test fetches the same numbers, as Homarr's
//! does.

use serde_json::Value;

use super::util::{bytes, num, thousands};
use crate::integrations::*;

pub fn register(r: &mut Registry) {
    // How the Custom API widget authenticates its requests (Homarr's getHttpAuthenticationAsync).
    r.http_auth
        .insert("romm", AdapterAuth::Static(HttpAuth::None));
    r.test.insert("romm", |c| {
        Box::pin(async move { stats(c).await.map(|_| ()) })
    });
    r.stats.insert("romm", |c| Box::pin(stats(c)));
}

async fn stats(c: Ctx) -> R<Vec<Stat>> {
    map(&c.json(c.get("/api/stats")).await?)
}

fn map(v: &Value) -> R<Vec<Stat>> {
    if !v["ROMS"].is_number() {
        return Err(Error::Parse("expected ROM counts".into()));
    }
    // Older RomM versions call the total FILESIZE, newer ones TOTAL_FILESIZE_BYTES.
    let size = v
        .get("FILESIZE")
        .filter(|s| s.is_number())
        .or_else(|| v.get("TOTAL_FILESIZE_BYTES").filter(|s| s.is_number()));
    let size =
        size.ok_or_else(|| Error::Parse("expected FILESIZE or TOTAL_FILESIZE_BYTES".into()))?;
    Ok(vec![
        stat("Platforms", thousands(num(&v["PLATFORMS"]))),
        stat("ROMs", thousands(num(&v["ROMS"]))),
        stat("Saves", thousands(num(&v["SAVES"]))),
        stat("States", thousands(num(&v["STATES"]))),
        stat("Screenshots", thousands(num(&v["SCREENSHOTS"]))),
        stat("Total file size", bytes(num(size))),
    ])
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn maps() {
        let v = json!({ "PLATFORMS": 5, "ROMS": 1234, "SAVES": 1, "STATES": 2, "SCREENSHOTS": 3, "TOTAL_FILESIZE_BYTES": 1048576 });
        let s = map(&v).unwrap();
        assert_eq!(s[1].value, "1,234");
        assert_eq!(s[5].value, "1.0 MB");
        assert!(map(&json!({ "ROMS": 1 })).is_err());
    }
}
