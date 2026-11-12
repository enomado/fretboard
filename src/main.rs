#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
use eframe::NativeOptions;
#[cfg(not(target_os = "android"))]
use fretboard::app::create_app;

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
#[derive(serde::Deserialize)]
struct HotReloadMsg {
    jump_table: Option<subsecond::JumpTable>,
    for_pid:    Option<u32>,
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
#[derive(serde::Deserialize)]
enum DevserverMsg {
    HotReload(HotReloadMsg),
    #[serde(other)]
    Other,
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn connect_subsecond() {
    let Some(endpoint) = dioxus_cli_config::devserver_ws_endpoint() else {
        return;
    };

    std::thread::spawn(move || {
        let uri = format!(
            "{endpoint}?aslr_reference={}&build_id={}&pid={}",
            subsecond::aslr_reference(),
            dioxus_cli_config::build_id(),
            std::process::id()
        );

        // The endpoint exists only because `dx serve` launched us and exported
        // its address; failing to reach it means hot reload is off for this run,
        // which the developer should see instead of guessing why edits do nothing.
        let (mut websocket, _) = match tungstenite::connect(&uri) {
            Ok(v) => v,
            Err(err) => {
                eprintln!("subsecond: devserver {uri} unreachable, hot reload off: {err}");
                return;
            }
        };

        while let Ok(msg) = websocket.read() {
            if let tungstenite::Message::Text(text) = msg
                && let Ok(DevserverMsg::HotReload(msg)) = serde_json::from_str(&text)
                && msg.for_pid == Some(std::process::id())
                && let Some(jump_table) = msg.jump_table
            {
                // SAFETY: trust rests on the producer, not on anything checked here.
                // The table comes from the `dx serve` instance that built and
                // launched this very binary (its address is in our environment
                // only in that case); dx links the patch against this build's
                // symbols, and `apply_patch` rebases every address by the
                // difference between `table.aslr_reference` and our live
                // `aslr_reference()` sent in the handshake above. The `for_pid`
                // match only routes the message to this process among several
                // clients of one devserver; it does not validate the pointers.
                // A malformed table is UB by subsecond's contract — this path is
                // a dev-only build feature and never runs without dx.
                let patched = unsafe { subsecond::apply_patch(jump_table) };
                // Dlopen of the patch library is an external failure (file gone,
                // linker output broken). Report and keep listening: the next save
                // produces a fresh patch, whereas a panic here would silently kill
                // hot reload for the rest of the session.
                if let Err(err) = patched {
                    eprintln!("subsecond: patch not applied: {err}");
                }
            }
        }
    });
}

#[cfg(not(any(target_arch = "wasm32", target_os = "android")))]
fn main() -> eframe::Result {
    connect_subsecond();

    subsecond::call(|| {
        eframe::run_native(
            "fretboard",
            NativeOptions::default(),
            Box::new(|cc| Ok(Box::new(create_app(cc)))),
        )
    })
}

#[cfg(target_arch = "wasm32")]
fn main() {
    use wasm_bindgen::JsCast;

    let web_options = eframe::WebOptions::default();
    wasm_bindgen_futures::spawn_local(async {
        let document = web_sys::window().unwrap().document().unwrap();
        let canvas = document
            .get_element_by_id("fretboard_canvas")
            .unwrap()
            .dyn_into::<web_sys::HtmlCanvasElement>()
            .unwrap();

        eframe::WebRunner::new()
            .start(canvas, web_options, Box::new(|cc| Ok(Box::new(create_app(cc)))))
            .await
            .unwrap();
    });
}

#[cfg(target_os = "android")]
fn main() {
}
