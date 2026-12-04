//! D2 against a real Monterrey server (skipped unless one is given):
//!
//!   MONTERREY_TEST_SERVER=http://127.0.0.1:18080 MONTERREY_TEST_USER=… MONTERREY_TEST_PASSWORD=… \
//!     cargo test -p monterrey-core --test server_sync -- --nocapture
//!
//! The server should have EPUBs in its library (tools/sample-library). The test
//! signs in as this computer and as a second device, and checks that reading
//! state travels both ways, that server books can be read and downloaded, and
//! that signing out revokes the token.

use monterrey_core::remote::Client;
use monterrey_core::{Core, Request, Response, Store};
use serde_json::{Value, json};

fn call(core: &Core, method: &str, path_and_query: &str, body: Value) -> Response {
    let (path, query) = path_and_query.split_once('?').unwrap_or((path_and_query, ""));
    let bytes = if body.is_null() { Vec::new() } else { serde_json::to_vec(&body).unwrap() };
    core.handle(&Request { method, path, query, body: &bytes })
}

fn json(r: &Response) -> Value {
    serde_json::from_slice(&r.body).unwrap_or(Value::Null)
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64
}

#[test]
fn syncs_with_a_server() {
    let (Ok(address), Ok(user), Ok(password)) = (
        std::env::var("MONTERREY_TEST_SERVER"),
        std::env::var("MONTERREY_TEST_USER"),
        std::env::var("MONTERREY_TEST_PASSWORD"),
    ) else {
        eprintln!("skipped: set MONTERREY_TEST_SERVER, MONTERREY_TEST_USER and MONTERREY_TEST_PASSWORD");
        return;
    };
    let dir = std::env::temp_dir().join(format!("monterrey-d2-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let core = Core::new(Store::open(dir.join("data"), dir.join("cache")));

    // Wrong password, then sign in.
    let r = call(
        &core,
        "POST",
        "/api/local/server/sign-in",
        json!({"address": address, "username": user, "password": "nope"}),
    );
    assert_eq!(r.status, 401, "{}", String::from_utf8_lossy(&r.body));
    let r = call(
        &core,
        "POST",
        "/api/local/server/sign-in",
        json!({"address": address, "name": "Test server", "username": user, "password": password}),
    );
    let status = json(&r);
    assert_eq!(r.status, 200, "{status}");
    assert_eq!(status["state"], "online", "{status}");
    assert!(status["books"].as_u64().unwrap() > 0, "{status}");
    eprintln!("signed in: {} books on the server", status["books"]);

    // A second device, to change things "elsewhere".
    let login = json!({"username": user, "password": password, "client": "device", "deviceName": "Test iPad", "platform": "ios"});
    let other = Client::new(&address, None).json("POST", "/api/auth/login", Some(&login)).unwrap();
    let other_device = other["device"]["id"].as_i64().unwrap();
    let other = Client::new(&address, other["token"].as_str().map(String::from));

    // The server's books are in the library; pick an EPUB.
    let list = json(&call(&core, "GET", "/api/books?source=server&sort=title&limit=500", Value::Null));
    let book = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|b| b["format"] == "epub")
        .expect("an EPUB on the server")
        .clone();
    let id = book["id"].as_str().unwrap().to_string();
    eprintln!("reading {} ({id})", book["title"]);
    let local = json(&call(&core, "GET", "/api/books?source=computer", Value::Null));
    assert_eq!(local["total"], 0);

    // Detail and reading go through the server.
    let detail = json(&call(&core, "GET", &format!("/api/books/{id}"), Value::Null));
    assert_eq!(detail["desktop"]["server"], true);
    assert_eq!(detail["desktop"]["local"], false);
    assert!(!detail["contents"].as_array().unwrap().is_empty());
    let manifest = call(&core, "GET", &format!("/api/books/{id}/pub/manifest.json"), Value::Null);
    assert_eq!(manifest.status, 200);
    let manifest = json(&manifest);
    let first = manifest["readingOrder"][0]["href"].as_str().unwrap().to_string();
    let chapter = call(&core, "GET", &format!("/api/books/{id}/pub/{first}"), Value::Null);
    assert_eq!(chapter.status, 200, "{first}");
    assert!(chapter.mime.contains("html"), "{}", chapter.mime);
    let cover = call(&core, "GET", &format!("/api/books/{id}/cover?size=sm"), Value::Null);
    assert_eq!(cover.status, 200);

    // A position here reaches the server (and the other device).
    let t = now();
    let locator = json!({"href": first, "type": "application/xhtml+xml", "locations": {"position": 3, "progression": 0.5, "totalProgression": 0.01}});
    let r = call(
        &core,
        "PUT",
        &format!("/api/books/{id}/progress"),
        json!({"locator": locator, "totalProgression": 0.01, "updatedAt": t}),
    );
    assert_eq!(r.status, 200);
    call(&core, "PUT", &format!("/api/books/{id}/state"), json!({"status": "reading", "opened": true, "updatedAt": t}));
    core.sync_now(true).unwrap();
    let there = other.json("GET", &format!("/api/books/{id}/progress"), None).unwrap();
    assert_eq!(there["progressUpdatedAt"], t);
    assert_eq!(there["locator"]["locations"]["position"], 3);
    assert_eq!(json(&call(&core, "GET", "/api/local/server", Value::Null))["pending"], 0);

    // A newer position and a highlight from the other device arrive here.
    let t2 = t + 1000;
    let locator2 = json!({"href": first, "type": "application/xhtml+xml", "locations": {"position": 5, "progression": 0.9, "totalProgression": 0.02}});
    other
        .json(
            "PUT",
            &format!("/api/books/{id}/progress"),
            Some(&json!({"locator": locator2, "totalProgression": 0.02, "updatedAt": t2, "deviceId": other_device})),
        )
        .unwrap();
    let highlight = json!({"locator": {"href": first, "type": "application/xhtml+xml", "text": {"highlight": "a sentence"}}, "color": "sage", "note": "from the iPad", "updatedAt": t2});
    other.json("PUT", &format!("/api/books/{id}/highlights/d2-test"), Some(&highlight)).unwrap();
    core.sync_now(false).unwrap();
    let here = json(&call(&core, "GET", &format!("/api/books/{id}/progress"), Value::Null));
    assert_eq!(here["progressUpdatedAt"], t2);
    assert_eq!(here["deviceName"], "Test iPad");
    let highlights = json(&call(&core, "GET", &format!("/api/books/{id}/highlights"), Value::Null));
    assert!(
        highlights.as_array().unwrap().iter().any(|h| h["id"] == "d2-test" && h["value"]["note"] == "from the iPad")
    );
    // An older write from this computer loses.
    call(
        &core,
        "PUT",
        &format!("/api/books/{id}/progress"),
        json!({"locator": locator, "totalProgression": 0.01, "updatedAt": t + 10}),
    );
    let here = json(&call(&core, "GET", &format!("/api/books/{id}/progress"), Value::Null));
    assert_eq!(here["progressUpdatedAt"], t2);

    // Reading settings: the newer side wins.
    let settings_at = now();
    call(
        &core,
        "PUT",
        "/api/me/settings",
        json!({"settings": {"justify": false}, "version": 2, "updatedAt": settings_at}),
    );
    core.sync_now(false).unwrap();
    let there = other.json("GET", "/api/me/settings", None).unwrap();
    assert_eq!(there["updatedAt"], settings_at);
    assert_eq!(there["settings"]["justify"], false);

    // Download, read locally, remove.
    let r = call(&core, "POST", "/api/local/server/downloads", json!({"id": id}));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    assert_eq!(json(&r)["id"], id.as_str(), "the local fingerprint matches the server's id");
    let detail = json(&call(&core, "GET", &format!("/api/books/{id}"), Value::Null));
    assert_eq!(
        detail["desktop"],
        json!({"local": true, "server": true, "downloaded": true, "serverName": "Test server"})
    );
    assert_eq!(detail["state"]["locator"]["locations"]["position"], 5, "the downloaded copy keeps the synced place");
    let local = json(&call(&core, "GET", "/api/books?source=computer", Value::Null));
    assert_eq!(local["total"], 1);
    assert_eq!(call(&core, "DELETE", &format!("/api/local/server/downloads/{id}"), Value::Null).status, 204);
    let detail = json(&call(&core, "GET", &format!("/api/books/{id}"), Value::Null));
    assert_eq!(detail["desktop"]["local"], false);

    // The same file in a library folder: until linked it's listed twice (the
    // server's JSON has no fingerprint to match on); Download links the copy.
    let books = concat!(env!("CARGO_MANIFEST_DIR"), "/../../tools/sample-library/books/Books");
    let r = call(&core, "POST", "/api/local/folders", json!({"path": books}));
    assert_eq!(r.status, 200, "{}", String::from_utf8_lossy(&r.body));
    let before = json(&call(&core, "GET", "/api/books?limit=500", Value::Null))["total"].as_u64().unwrap();
    let r = call(&core, "POST", "/api/local/server/downloads", json!({"id": id}));
    assert_eq!(json(&r)["id"], id.as_str());
    let after = json(&call(&core, "GET", "/api/books?limit=500", Value::Null))["total"].as_u64().unwrap();
    assert_eq!(after, before - 1);
    let detail = json(&call(&core, "GET", &format!("/api/books/{id}"), Value::Null));
    assert_eq!(detail["desktop"]["local"], true);
    assert_eq!(detail["desktop"]["downloaded"], false);
    assert_eq!(detail["state"]["locator"]["locations"]["position"], 5);
    assert!(
        !dir.join("data/downloads")
            .read_dir()
            .map(|mut d| d.any(|e| e.is_ok_and(|e| e.path().extension().is_some_and(|x| x == "epub"))))
            .unwrap_or(false)
    );

    // Sign out revokes this computer's token.
    let token = core.server.client().unwrap();
    let r = call(&core, "POST", "/api/local/server/sign-out", Value::Null);
    assert_eq!(json(&r)["state"], "signed-out");
    assert!(token.json("GET", "/api/me", None).unwrap_err().signed_out());
    let local = json(&call(&core, "GET", "/api/books?source=server", Value::Null));
    assert_eq!(local["total"], 0, "no server books after signing out");
    let _ = other.json("POST", "/api/auth/logout", None);
    let _ = std::fs::remove_dir_all(&dir);
}
