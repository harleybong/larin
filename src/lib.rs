//! Larin, casa inteligente Tuya em Rust, sem Java nosso.
//!
//! Interface Slint idêntica à prévia aprovada, núcleo pelos mesmos
//! caminhos do CasaQR 0.2: QR do Smart Life sem conta de
//! desenvolvedor, aparelhos e canais booleanos da nuvem da Tuya.

pub mod cloud;
pub mod i18n;
#[cfg(target_os = "android")]
pub mod keystore;
pub mod store;

use cloud::{Client, Device, UreqTransport};
use i18n::{strings, Lang};
use slint::{Image, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::sync::{Arc, Mutex};

slint::include_modules!();

pub const VERSION: &str = "1.0.0";

#[derive(Clone)]
enum Pending {
    Command {
        device_id: String,
        code: String,
        value: bool,
    },
    Scene(usize),
    Disconnect,
}

struct State {
    devices: Vec<Device>,
    prefs: store::Prefs,
    lang: Lang,
    user_code: String,
    qr_content: Option<String>,
    active_room: String,
    sheet_device: Option<usize>,
    pending: Option<Pending>,
    connected: bool,
    home_name: Option<String>,
}

type SharedState = Arc<Mutex<State>>;
type SharedClient = Arc<Mutex<Client<UreqTransport>>>;

fn system_lang() -> Lang {
    #[cfg(target_os = "android")]
    if let Some(code) = keystore::system_language() {
        return Lang::from_code(&code);
    }
    let env = std::env::var("LANG").unwrap_or_default();
    Lang::from_code(&env)
}

fn greeting(lang: Lang) -> &'static str {
    let s = strings(lang);
    let hour = current_hour();
    if (5..12).contains(&hour) {
        s.greeting_morning
    } else if (12..18).contains(&hour) {
        s.greeting_afternoon
    } else {
        s.greeting_evening
    }
}

fn current_hour() -> u32 {
    // Sem dependência de fuso: no Android o relógio local vem do
    // sistema via JNI, fora dele cai para a noite da prévia.
    #[cfg(target_os = "android")]
    {
        use std::sync::atomic::Ordering;
        let vm_ptr = store::ANDROID_VM.load(Ordering::SeqCst);
        if vm_ptr != 0 {
            if let Ok(vm) = unsafe { jni::JavaVM::from_raw(vm_ptr as *mut _) } {
                if let Ok(mut env) = vm.attach_current_thread() {
                    if let Ok(now) = env.call_static_method(
                        "java/time/LocalTime",
                        "now",
                        "()Ljava/time/LocalTime;",
                        &[],
                    ) {
                        if let Ok(obj) = now.l() {
                            if let Ok(h) = env.call_method(&obj, "getHour", "()I", &[]) {
                                if let Ok(h) = h.i() {
                                    return h as u32;
                                }
                            }
                        }
                    }
                    if env.exception_check().unwrap_or(false) {
                        let _ = env.exception_clear();
                    }
                }
            }
        }
    }
    20
}

fn device_kind(device: &Device) -> i32 {
    let name = device.name.to_lowercase();
    if device.channels.len() > 1
        || name.contains("interruptor")
        || name.contains("switch")
        || name.contains("interruptor")
    {
        1
    } else if name.contains("fita") || name.contains("strip") || name.contains("led") {
        3
    } else if name.contains("tomada") || name.contains("plug") || name.contains("enchufe") {
        2
    } else if name.contains("ar-condicionado")
        || name.contains("ar condicionado")
        || name.contains("air")
        || name.contains("aire")
    {
        4
    } else {
        0
    }
}

fn channel_label(lang: Lang, code: &str, number: i32) -> String {
    let s = strings(lang);
    if number >= 100 {
        "Backlight".to_string()
    } else if number == 0 {
        s.light.to_string()
    } else if code == "switch" {
        s.on.to_string().replace(s.on, s.light)
    } else {
        format!("{} {}", s.channel, number)
    }
}

fn channel_model(lang: Lang, channels: &[crate::cloud::Channel]) -> ModelRc<ChannelItem> {
    ModelRc::new(VecModel::from(
        channels
            .iter()
            .map(|c| ChannelItem {
                code: c.code.clone().into(),
                label: channel_label(lang, &c.code, c.number).into(),
                state: match c.on {
                    Some(true) => 1,
                    Some(false) => 0,
                    None => -1,
                },
            })
            .collect::<Vec<_>>(),
    ))
}

fn apply_strings(ui: &MainWindow, state: &State) {
    let s = strings(state.lang);
    let i = ui.global::<I18n>();
    i.set_greeting(greeting(state.lang).into());
    i.set_your_home(
        state
            .home_name
            .clone()
            .unwrap_or_else(|| s.your_home.to_string())
            .into(),
    );
    i.set_home_initial(
        state
            .home_name
            .as_deref()
            .and_then(|n| n.trim().chars().next())
            .map(|c| c.to_uppercase().to_string())
            .unwrap_or_else(|| "L".to_string())
            .into(),
    );
    i.set_hero_title(if state.connected {
        s.all_connected.into()
    } else {
        s.not_connected.into()
    });
    i.set_hero_sub(if state.connected {
        s.connected_sub.into()
    } else {
        s.not_connected_sub.into()
    });
    i.set_pill(if state.connected {
        s.in_cloud.into()
    } else {
        s.offline_pill.into()
    });
    i.set_stat_devices(s.stat_devices.into());
    i.set_stat_on(s.stat_on.into());
    i.set_stat_channels(s.stat_channels.into());
    i.set_devices(s.devices.into());
    i.set_only_connected(s.only_connected.into());
    i.set_empty_home(s.empty_home.into());
    i.set_empty_home_sub(s.empty_home_sub.into());
    i.set_refresh(s.refresh.into());
    i.set_one_tap(s.one_tap.into());
    i.set_scenes(s.scenes.into());
    i.set_scene_active(s.scene_active.into());
    i.set_scenes_note(s.scenes_note.into());
    i.set_smart_life(s.smart_life.into());
    i.set_connect(s.connect.into());
    i.set_scan_title(s.scan_title.into());
    i.set_scan_sub(s.scan_sub.into());
    i.set_user_code(s.user_code.into());
    i.set_user_code_hint(s.user_code_hint.into());
    i.set_user_code_where(s.user_code_where.into());
    i.set_generate_qr(s.generate_qr.into());
    i.set_authorized(s.authorized.into());
    i.set_back(s.back.into());
    i.set_qr_private(s.qr_private.into());
    i.set_save_qr(s.save_qr.into());
    i.set_step1_title(s.step1_title.into());
    i.set_step1_sub(s.step1_sub.into());
    i.set_step2_title(s.step2_title.into());
    i.set_step2_sub(s.step2_sub.into());
    i.set_step3_title(s.step3_title.into());
    i.set_step3_sub(s.step3_sub.into());
    i.set_honest_note(s.honest_note.into());
    i.set_your_way(s.your_way.into());
    i.set_settings(s.settings.into());
    i.set_appearance(s.appearance.into());
    i.set_interface_mode(s.interface_mode.into());
    i.set_interface_mode_sub(s.interface_mode_sub.into());
    i.set_normal(s.normal.into());
    i.set_dark_theme(s.dark_theme.into());
    i.set_dark_theme_sub(s.dark_theme_sub.into());
    i.set_account_devices(s.account_devices.into());
    i.set_account_sub(if state.connected {
        s.account_connected_sub.into()
    } else {
        s.account_disconnected_sub.into()
    });
    i.set_account_state(if state.connected {
        s.connected.into()
    } else {
        s.disconnected.into()
    });
    i.set_refresh_devices(s.refresh_devices.into());
    i.set_refresh_devices_sub(s.refresh_devices_sub.into());
    i.set_now(s.now.into());
    i.set_disconnect(s.disconnect.into());
    i.set_disconnect_sub(s.disconnect_sub.into());
    i.set_general(s.general.into());
    i.set_language(s.language.into());
    i.set_language_sub(s.language_sub.into());
    i.set_app_update(s.app_update.into());
    i.set_app_update_sub(s.app_update_sub.into());
    i.set_check(s.check.into());
    i.set_support(s.support.into());
    i.set_support_sub(s.support_sub.into());
    i.set_home_tab(s.home_tab.into());
    i.set_scenes_tab(s.scenes_tab.into());
    i.set_connect_tab(s.connect_tab.into());
    i.set_settings_tab(s.settings_tab.into());
    i.set_functions_available(s.functions_available.into());
    i.set_cancel(s.cancel.into());
    i.set_confirm(s.confirm.into());
    i.set_keyboard_done(s.keyboard_done.into());
    i.set_on(s.on.into());
    i.set_off(s.off.into());
    let theme = ui.global::<Theme>();
    theme.set_glass(state.prefs.glass);
    theme.set_oled(state.prefs.oled);
    ui.set_language_label(match state.prefs.lang.as_deref() {
        Some("pt") => "Português".into(),
        Some("en") => "English".into(),
        Some("es") => "Español".into(),
        _ => s.system.into(),
    });
    ui.set_connected(state.connected);
}

fn room_of(device: &Device) -> Option<String> {
    // Só cômodo de verdade. Categoria da Tuya, kg, wnykq e afins, não
    // é cômodo e não aparece como filtro nem como subtítulo.
    device.room.clone().filter(|r| !r.is_empty())
}

fn scene_target(scene: usize, device: &Device, code: &str) -> bool {
    let is_light = code == "switch_led" || device_kind(device) == 0 || device_kind(device) == 3;
    match scene {
        0 => is_light, // Cinema
        1 => false,    // Boa noite
        2 => true,     // Chegar em casa
        _ => is_light, // Tocar violão
    }
}

fn version_tuple(v: &str) -> (u32, u32, u32) {
    let mut parts = v.trim_start_matches('v').split('.').map(|p| {
        p.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u32>()
            .unwrap_or(0)
    });
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}

/// Verifica a release mais nova no GitHub e abre a pagina dela
/// para baixar quando houver versao nova.
fn check_update(lang: Lang) -> String {
    let s = strings(lang);
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(15)))
        .build()
        .new_agent();
    let reply = agent
        .get("https://api.github.com/repos/harleybong/larin/releases/latest")
        .header("User-Agent", "Larin")
        .call();
    let Ok(mut reply) = reply else {
        return s.update_no_channel.to_string();
    };
    let Ok(text) = reply.body_mut().read_to_string() else {
        return s.update_no_channel.to_string();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return s.update_no_channel.to_string();
    };
    let tag = json.get("tag_name").and_then(|v| v.as_str()).unwrap_or("");
    if version_tuple(tag) <= version_tuple(VERSION) {
        return s.update_latest.to_string();
    }
    let url = json
        .get("html_url")
        .and_then(|v| v.as_str())
        .unwrap_or("https://github.com/harleybong/larin/releases");
    #[cfg(target_os = "android")]
    let _ = keystore::open_url(url);
    format!("{} {tag}", s.update_available)
}

fn refresh_models(ui: &MainWindow, state: &State) {
    let s = strings(state.lang);
    // Cômodos reais dos aparelhos, com Todos na frente.
    let mut rooms: Vec<String> = vec![s.all_rooms.to_string()];
    for d in &state.devices {
        if let Some(room) = room_of(d) {
            if !rooms.contains(&room) {
                rooms.push(room);
            }
        }
    }
    let active = if state.active_room.is_empty() {
        s.all_rooms.to_string()
    } else {
        state.active_room.clone()
    };
    ui.set_rooms(ModelRc::new(VecModel::from(
        rooms
            .iter()
            .map(|r| slint::SharedString::from(r.as_str()))
            .collect::<Vec<_>>(),
    )));
    ui.set_active_room(active.clone().into());

    let items: Vec<DeviceItem> = state
        .devices
        .iter()
        .enumerate()
        .filter(|(_, d)| active == s.all_rooms || room_of(d).as_deref() == Some(active.as_str()))
        .map(|(index, d)| {
            let primary = d.primary_channel();
            let state_label = if !d.online {
                s.offline.to_string()
            } else {
                match primary.and_then(|c| c.on) {
                    Some(_) if d.any_on() => s.on.to_string(),
                    Some(_) => s.off.to_string(),
                    None if d.channels.is_empty() => s.no_compatible.to_string(),
                    None => s.no_reading.to_string(),
                }
            };
            let subtitle = match room_of(d) {
                Some(room) if !d.online => format!("{room} · {}", s.offline),
                Some(room) => room,
                None if !d.online => s.offline.to_string(),
                None => String::new(),
            };
            DeviceItem {
                index: index as i32,
                name: d.name.clone().into(),
                subtitle: subtitle.into(),
                state_label: state_label.into(),
                on: d.any_on(),
                online: d.online,
                kind: device_kind(d),
                has_switch: primary.is_some(),
                channels: channel_model(state.lang, &d.channels[..d.channels.len().min(2)]),
                channels_b: channel_model(
                    state.lang,
                    &d.channels[d.channels.len().min(2)..],
                ),
            }
        })
        .collect();
    ui.set_devices(ModelRc::new(VecModel::from(items)));
    ui.set_device_count(state.devices.len() as i32);
    ui.set_on_count(state.devices.iter().filter(|d| d.any_on()).count() as i32);
    ui.set_channel_count(
        state
            .devices
            .iter()
            .map(|d| d.channels.len())
            .sum::<usize>() as i32,
    );

    let scene_defs = [
        (
            s.scene_cinema,
            s.scene_cinema_sub,
            slint::Color::from_rgb_u8(0x3b, 0x21, 0x60),
        ),
        (
            s.scene_night,
            s.scene_night_sub,
            slint::Color::from_rgb_u8(0x0e, 0x4a, 0x66),
        ),
        (
            s.scene_arrive,
            s.scene_arrive_sub,
            slint::Color::from_rgb_u8(0x7c, 0x4a, 0x12),
        ),
        (
            s.scene_guitar,
            s.scene_guitar_sub,
            slint::Color::from_rgb_u8(0x5c, 0x2e, 0x14),
        ),
    ];
    let scenes: Vec<SceneItem> = scene_defs
        .iter()
        .enumerate()
        .map(|(i, (title, sub, tint))| {
            let active = state.connected
                && !state.devices.is_empty()
                && state.devices.iter().all(|d| {
                    d.channels
                        .iter()
                        .all(|c| c.on == Some(scene_target(i, d, &c.code)))
                });
            SceneItem {
                title: (*title).into(),
                subtitle: (*sub).into(),
                kind: i as i32,
                tint: *tint,
                active,
            }
        })
        .collect();
    ui.set_scenes(ModelRc::new(VecModel::from(scenes)));

    if let Some(index) = state.sheet_device {
        if let Some(d) = state.devices.get(index) {
            ui.set_sheet_name(d.name.clone().into());
            let sub = match room_of(d) {
                Some(room) => format!("{room} · {}", if d.any_on() { s.on } else { s.off }),
                None => {
                    if d.any_on() {
                        s.on.to_string()
                    } else {
                        s.off.to_string()
                    }
                }
            };
            ui.set_sheet_subtitle(sub.into());
            let on_count = d.channels.iter().filter(|c| c.on == Some(true)).count();
            ui.set_sheet_big(
                if d.channels.len() > 1 {
                    format!("{on_count}/{}", d.channels.len())
                } else if d.any_on() {
                    s.on.to_string()
                } else {
                    s.off.to_string()
                }
                .into(),
            );
            ui.set_sheet_channels(ModelRc::new(VecModel::from(
                d.channels
                    .iter()
                    .map(|c| ChannelItem {
                        code: c.code.clone().into(),
                        label: channel_label(state.lang, &c.code, c.number).into(),
                        state: match c.on {
                            Some(true) => 1,
                            Some(false) => 0,
                            None => -1,
                        },
                    })
                    .collect::<Vec<_>>(),
            )));
            ui.set_sheet_functions(d.functions.join(", ").into());
        }
    }
}

fn qr_image(content: &str) -> Image {
    let Ok(code) = qrcode::QrCode::new(content.as_bytes()) else {
        return Image::default();
    };
    let modules = code.width();
    let scale = 8usize;
    let quiet = 2usize;
    let size = (modules + quiet * 2) * scale;
    let mut buffer = SharedPixelBuffer::<Rgba8Pixel>::new(size as u32, size as u32);
    let colors = code.to_colors();
    for y in 0..size {
        for x in 0..size {
            let mx = x / scale;
            let my = y / scale;
            let dark = mx >= quiet
                && my >= quiet
                && mx < quiet + modules
                && my < quiet + modules
                && colors[(my - quiet) * modules + (mx - quiet)] == qrcode::Color::Dark;
            buffer.make_mut_slice()[y * size + x] = if dark {
                Rgba8Pixel::new(0x14, 0x1b, 0x26, 0xff)
            } else {
                Rgba8Pixel::new(0xff, 0xff, 0xff, 0xff)
            };
        }
    }
    Image::from_rgba8(buffer)
}

/// PNG do QR real gerado, grande e com margem, para o Smart Life
/// ler da galeria no mesmo aparelho. Apagar depois do uso.
pub fn qr_png_bytes(content: &str) -> Result<Vec<u8>, String> {
    let code = qrcode::QrCode::new(content.as_bytes()).map_err(|e| e.to_string())?;
    let modules = code.width();
    let scale = 24usize;
    let quiet = 4usize;
    let size = (modules + quiet * 2) * scale;
    let colors = code.to_colors();
    let mut pixels = vec![255u8; size * size];
    for y in 0..size {
        for x in 0..size {
            let mx = x / scale;
            let my = y / scale;
            let dark = mx >= quiet
                && my >= quiet
                && mx < quiet + modules
                && my < quiet + modules
                && colors[(my - quiet) * modules + (mx - quiet)] == qrcode::Color::Dark;
            if dark {
                pixels[y * size + x] = 0;
            }
        }
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, size as u32, size as u32);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer
            .write_image_data(&pixels)
            .map_err(|e| e.to_string())?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn png_do_qr_e_legivel_e_confere() {
        let content = "tuyaSmart--qrLogin?token=teste123";
        let bytes = super::qr_png_bytes(content).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n");
        let decoder = png::Decoder::new(std::io::Cursor::new(&bytes));
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0u8; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).unwrap();
        assert!(info.width >= 700);
        // O centro do módulo de busca do canto tem que ser escuro e
        // a margem clara: o desenho é o QR gerado, não um enfeite.
        let size = info.width as usize;
        assert_eq!(buf[0], 255);
        assert_eq!(buf[size - 1], 255);
        let dark = buf[..size * size].iter().filter(|&&p| p == 0).count();
        let ratio = dark as f64 / (size * size) as f64;
        assert!((0.25..0.60).contains(&ratio), "proporção escura {ratio}");
    }
}

fn set_status(ui: &MainWindow, text: &str) {
    ui.set_status_text(text.into());
}

fn persist_session(client: &SharedClient) {
    if let Ok(client) = client.lock() {
        if let Some(session) = &client.session {
            let _ = store::save_session(session);
        }
    }
}

/// Roda trabalho de rede fora da interface e volta para a tela.
fn spawn_job<F>(ui: &MainWindow, state: &SharedState, client: &SharedClient, job: F)
where
    F: FnOnce(&mut Client<UreqTransport>, &mut State) -> Result<String, String> + Send + 'static,
{
    ui.set_busy(true);
    let weak = ui.as_weak();
    let state = state.clone();
    let client = client.clone();
    std::thread::spawn(move || {
        let result = {
            let mut client_guard = client.lock().unwrap();
            let mut state_guard = state.lock().unwrap();
            job(&mut client_guard, &mut state_guard)
        };
        persist_session(&client);
        let _ = slint::invoke_from_event_loop(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_busy(false);
                if let Ok(state) = state.lock() {
                    apply_strings(&ui, &state);
                    refresh_models(&ui, &state);
                }
                match result {
                    Ok(msg) => set_status(&ui, &msg),
                    Err(msg) => set_status(&ui, &msg),
                }
            }
        });
    });
}

fn refresh_devices(ui: &MainWindow, state: &SharedState, client: &SharedClient) {
    let lang = state.lock().map(|s| s.lang).unwrap_or(Lang::Pt);
    let s = strings(lang);
    set_status(ui, s.refreshing);
    #[cfg(feature = "demo")]
    {
        let _ = client;
        if let Ok(mut st) = state.lock() {
            st.devices = demo_devices();
            st.connected = true;
        }
        if let Ok(st) = state.lock() {
            apply_strings(ui, &st);
            refresh_models(ui, &st);
        }
        set_status(ui, "");
        return;
    }
    #[cfg(not(feature = "demo"))]
    spawn_job(ui, state, client, move |client, st| {
        let known: std::collections::HashMap<String, (Vec<String>, Option<String>)> = st
            .devices
            .iter()
            .map(|d| (d.id.clone(), (d.functions.clone(), d.room.clone())))
            .collect();
        match client.devices_known(&known) {
            Ok((devices, home_name)) => {
                store::save_devices_cache(&devices);
                if let Some(name) = &home_name {
                    store::save_home_name(name);
                    st.home_name = Some(name.clone());
                }
                st.devices = devices;
                st.connected = true;
                Ok(String::new())
            }
            Err(e) => Err(format!("{} ({e})", strings(st.lang).failed)),
        }
    });
}

#[cfg(feature = "demo")]
fn demo_devices() -> Vec<Device> {
    use cloud::Channel;
    let ch = |code: &str, number: i32, on: bool| Channel {
        code: code.into(),
        number,
        on: Some(on),
    };
    vec![
        Device {
            id: "demo1".into(),
            name: "Luz do teto".into(),
            category: "dj".into(),
            room: Some("Sala".into()),
            online: true,
            channels: vec![ch("switch_led", 0, true)],
            functions: vec!["switch_led".into(), "bright_value".into()],
        },
        Device {
            id: "demo2".into(),
            name: "Fita de LED".into(),
            category: "dd".into(),
            room: Some("Cozinha".into()),
            online: true,
            channels: vec![ch("switch_led", 0, false)],
            functions: vec!["switch_led".into()],
        },
        Device {
            id: "demo3".into(),
            name: "Interruptor da cozinha".into(),
            category: "kg".into(),
            room: Some("Cozinha".into()),
            online: true,
            channels: vec![ch("switch_1", 1, true), ch("switch_2", 2, false)],
            functions: vec!["switch_1".into(), "switch_2".into()],
        },
        Device {
            id: "demo4".into(),
            name: "Tomada do PC".into(),
            category: "cz".into(),
            room: Some("Escritório".into()),
            online: true,
            channels: vec![ch("switch", 1, true)],
            functions: vec!["switch".into()],
        },
    ]
}

pub fn run() -> Result<(), slint::PlatformError> {
    let ui = MainWindow::new()?;
    let prefs = store::load_prefs();
    let lang = prefs
        .lang
        .as_deref()
        .map(Lang::from_code)
        .unwrap_or_else(system_lang);
    let state: SharedState = Arc::new(Mutex::new(State {
        devices: Vec::new(),
        prefs,
        lang,
        user_code: String::new(),
        qr_content: None,
        active_room: String::new(),
        sheet_device: None,
        pending: None,
        connected: false,
        home_name: store::load_home_name(),
    }));
    let client: SharedClient = Arc::new(Mutex::new(Client::new(UreqTransport::new())));

    // Sessão guardada volta sem pedir QR de novo.
    #[cfg(not(feature = "demo"))]
    if store::has_session() {
        match store::load_session() {
            Ok(session) => {
                if let Ok(mut c) = client.lock() {
                    c.session = Some(session);
                }
                if let Ok(mut st) = state.lock() {
                    st.connected = true;
                    st.devices = store::load_devices_cache();
                }
                ui.set_page(0);
            }
            Err(_) => {
                ui.set_page(2);
            }
        }
    }
    #[cfg(feature = "demo")]
    {
        if let Ok(mut st) = state.lock() {
            st.connected = true;
            st.devices = demo_devices();
        }
        ui.set_page(0);
    }
    #[cfg(target_os = "android")]
    if let Some(tab) = keystore::initial_tab() {
        let connected = state.lock().map(|s| s.connected).unwrap_or(false);
        if connected && (0..=3).contains(&tab) {
            ui.set_page(tab);
        } else if tab == 2 || tab == 3 {
            ui.set_page(tab);
        }
    }
    if let Ok(st) = state.lock() {
        apply_strings(&ui, &st);
        refresh_models(&ui, &st);
    }
    if state.lock().map(|s| s.connected).unwrap_or(false) {
        refresh_devices(&ui, &state, &client);
    }
    #[cfg(feature = "demo")]
    {
        // Ganchos só da auditoria visual no computador.
        if let Ok(page) = std::env::var("LARIN_PAGE") {
            if let Ok(page) = page.parse::<i32>() {
                ui.set_page(page);
            }
        }
        if std::env::var("LARIN_GLASS").is_ok() {
            if let Ok(mut st) = state.lock() {
                st.prefs.glass = true;
                apply_strings(&ui, &st);
            }
        }
        if std::env::var("LARIN_OLED").is_ok() {
            if let Ok(mut st) = state.lock() {
                st.prefs.oled = true;
                apply_strings(&ui, &st);
            }
        }
        if let Ok(lang) = std::env::var("LARIN_LANG") {
            if let Ok(mut st) = state.lock() {
                st.lang = Lang::from_code(&lang);
                apply_strings(&ui, &st);
                refresh_models(&ui, &st);
            }
        }
        if std::env::var("LARIN_DISCONNECTED").is_ok() {
            if let Ok(mut st) = state.lock() {
                st.connected = false;
                st.devices.clear();
                apply_strings(&ui, &st);
                refresh_models(&ui, &st);
            }
            ui.set_page(2);
        }
        if std::env::var("LARIN_SHEET").is_ok() {
            if let Ok(mut st) = state.lock() {
                st.sheet_device = Some(2);
                refresh_models(&ui, &st);
            }
            ui.set_sheet_open(true);
        }
        if std::env::var("LARIN_QR").is_ok() {
            if let Ok(mut st) = state.lock() {
                st.qr_content = Some("tuyaSmart--qrLogin?token=demo".into());
            }
            ui.set_qr_image(qr_image("tuyaSmart--qrLogin?token=demo"));
            ui.set_connect_step(1);
            ui.set_page(2);
        }
    }

    // ------------------------------------------------------------ navegação
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_tab_selected(move |page| {
            if let Some(ui) = weak.upgrade() {
                let connected = state.lock().map(|s| s.connected).unwrap_or(false);
                if connected || page >= 2 {
                    ui.set_page(page);
                    set_status(&ui, "");
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_back_pressed(move || {
            if let Some(ui) = weak.upgrade() {
                if ui.get_confirm_open() {
                    ui.set_confirm_open(false);
                    if let Ok(mut st) = state.lock() {
                        st.pending = None;
                    }
                } else if ui.get_sheet_open() {
                    ui.set_sheet_open(false);
                } else if ui.get_page() == 2 && ui.get_connect_step() == 1 {
                    ui.set_connect_step(0);
                } else if ui.get_page() != 0 {
                    let connected = state.lock().map(|s| s.connected).unwrap_or(false);
                    ui.set_page(if connected { 0 } else { 2 });
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_room_selected(move |room| {
            if let Some(ui) = weak.upgrade() {
                if let Ok(mut st) = state.lock() {
                    let all = strings(st.lang).all_rooms;
                    st.active_room = if room == all {
                        String::new()
                    } else {
                        room.to_string()
                    };
                    refresh_models(&ui, &st);
                }
            }
        });
    }

    // ------------------------------------------------------------ dispositivos
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_device_open(move |index| {
            if let Some(ui) = weak.upgrade() {
                if let Ok(mut st) = state.lock() {
                    st.sheet_device = Some(index as usize);
                    refresh_models(&ui, &st);
                }
                ui.set_sheet_open(true);
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_sheet_close(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_sheet_open(false);
            }
        });
    }
    // Comando e cena executam direto no toque, sem pedir confirmação.
    // O diálogo de confirmação fica só para desconectar a conta.
    let execute: std::rc::Rc<dyn Fn(Pending)> = {
        let weak = ui.as_weak();
        let state = state.clone();
        let client = client.clone();
        std::rc::Rc::new(move |pending: Pending| {
            let Some(ui) = weak.upgrade() else { return };
            match pending {
                Pending::Disconnect => {
                    store::clear_session();
                    if let Ok(mut c) = client.lock() {
                        c.clear();
                    }
                    if let Ok(mut st) = state.lock() {
                        st.connected = false;
                        st.devices.clear();
                        st.sheet_device = None;
                        apply_strings(&ui, &st);
                        refresh_models(&ui, &st);
                    }
                    ui.set_sheet_open(false);
                    ui.set_connect_step(0);
                    ui.set_page(2);
                    set_status(&ui, "");
                }
                Pending::Command {
                    device_id,
                    code,
                    value,
                } => {
                    let lang = state.lock().map(|s| s.lang).unwrap_or(Lang::Pt);
                    set_status(&ui, strings(lang).sending);
                    #[cfg(feature = "demo")]
                    {
                        if let Ok(mut st) = state.lock() {
                            for d in st.devices.iter_mut() {
                                if d.id == device_id {
                                    for c in d.channels.iter_mut() {
                                        if c.code == code {
                                            c.on = Some(value);
                                        }
                                    }
                                }
                            }
                            refresh_models(&ui, &st);
                        }
                        set_status(&ui, strings(lang).sent_check);
                    }
                    #[cfg(not(feature = "demo"))]
                    {
                        // Otimista: a tela muda na hora e o comando vai
                        // sozinho, sem reler a casa inteira depois, que
                        // era o que fazia demorar. Erro desfaz e avisa.
                        if let Ok(mut st) = state.lock() {
                            for d in st.devices.iter_mut() {
                                if d.id == device_id {
                                    for c in d.channels.iter_mut() {
                                        if c.code == code {
                                            c.on = Some(value);
                                        }
                                    }
                                }
                            }
                            refresh_models(&ui, &st);
                        }
                        let weak2 = ui.as_weak();
                        let state2 = state.clone();
                        let client2 = client.clone();
                        std::thread::spawn(move || {
                            let result = client2
                                .lock()
                                .unwrap()
                                .send(&device_id, &code, value)
                                .map_err(|e| e.to_string());
                            if result.is_err() {
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(ui) = weak2.upgrade() {
                                        if let Ok(mut st) = state2.lock() {
                                            for d in st.devices.iter_mut() {
                                                if d.id == device_id {
                                                    for c in d.channels.iter_mut() {
                                                        if c.code == code {
                                                            c.on = Some(!value);
                                                        }
                                                    }
                                                }
                                            }
                                            refresh_models(&ui, &st);
                                        }
                                        set_status(&ui, strings(lang).failed);
                                    }
                                });
                            }
                        });
                        set_status(&ui, "");
                    }
                }
                Pending::Scene(scene) => {
                    let lang = state.lock().map(|s| s.lang).unwrap_or(Lang::Pt);
                    set_status(&ui, strings(lang).sending);
                    #[cfg(feature = "demo")]
                    {
                        if let Ok(mut st) = state.lock() {
                            let devices = st.devices.clone();
                            for (i, d) in devices.iter().enumerate() {
                                for (j, c) in d.channels.iter().enumerate() {
                                    st.devices[i].channels[j].on =
                                        Some(scene_target(scene, d, &c.code));
                                }
                            }
                            refresh_models(&ui, &st);
                        }
                        set_status(&ui, strings(lang).sent_check);
                    }
                    #[cfg(not(feature = "demo"))]
                    {
                        let plan: Vec<(String, String, bool)> = match state.lock() {
                            Ok(mut st) => {
                                let plan: Vec<(String, String, bool)> = st
                                    .devices
                                    .iter()
                                    .filter(|d| d.online)
                                    .flat_map(|d| {
                                        d.channels.iter().filter(|c| c.number < 100).filter_map(move |c| {
                                            let target = scene_target(scene, d, &c.code);
                                            (c.on != Some(target))
                                                .then(|| (d.id.clone(), c.code.clone(), target))
                                        })
                                    })
                                    .collect();
                                for (id, code, value) in &plan {
                                    for d in st.devices.iter_mut() {
                                        if &d.id == id {
                                            for c in d.channels.iter_mut() {
                                                if &c.code == code {
                                                    c.on = Some(*value);
                                                }
                                            }
                                        }
                                    }
                                }
                                refresh_models(&ui, &st);
                                plan
                            }
                            Err(_) => Vec::new(),
                        };
                        let weak2 = ui.as_weak();
                        let client2 = client.clone();
                        std::thread::spawn(move || {
                            let mut failed = false;
                            for (id, code, value) in plan {
                                if client2.lock().unwrap().send(&id, &code, value).is_err() {
                                    failed = true;
                                }
                            }
                            if failed {
                                let _ = slint::invoke_from_event_loop(move || {
                                    if let Some(ui) = weak2.upgrade() {
                                        set_status(&ui, strings(lang).failed);
                                    }
                                });
                            }
                        });
                        set_status(&ui, "");
                    }
                }
            }
        })
    };
    let ask_command = {
        let weak = ui.as_weak();
        let state = state.clone();
        let execute = execute.clone();
        move |device_index: usize, code: Option<String>| {
            if weak.upgrade().is_none() {
                return;
            }
            let pending = {
                let Ok(st) = state.lock() else { return };
                let Some(device) = st.devices.get(device_index) else {
                    return;
                };
                let channel = match &code {
                    Some(code) => device.channels.iter().find(|c| &c.code == code),
                    None => device.primary_channel(),
                };
                let Some(channel) = channel else { return };
                if !device.online {
                    return;
                }
                Pending::Command {
                    device_id: device.id.clone(),
                    code: channel.code.clone(),
                    value: channel.on != Some(true),
                }
            };
            execute(pending);
        }
    };
    {
        let ask = ask_command.clone();
        ui.on_device_toggle(move |index| ask(index as usize, None));
    }
    {
        let ask = ask_command.clone();
        let state = state.clone();
        ui.on_channel_toggle(move |code| {
            let index = state
                .lock()
                .ok()
                .and_then(|st| st.sheet_device)
                .unwrap_or(0);
            ask(index, Some(code.to_string()));
        });
    }
    {
        let ask = ask_command.clone();
        ui.on_card_channel_toggle(move |index, code| {
            ask(index as usize, Some(code.to_string()))
        });
    }
    {
        let execute = execute.clone();
        ui.on_scene_apply(move |scene| execute(Pending::Scene(scene as usize)));
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_confirm_no(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_confirm_open(false);
                if let Ok(mut st) = state.lock() {
                    st.pending = None;
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let execute = execute.clone();
        ui.on_confirm_yes(move || {
            let Some(ui) = weak.upgrade() else { return };
            ui.set_confirm_open(false);
            let pending = state.lock().ok().and_then(|mut st| st.pending.take());
            if let Some(pending) = pending {
                execute(pending);
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let client = client.clone();
        ui.on_refresh(move || {
            if let Some(ui) = weak.upgrade() {
                refresh_devices(&ui, &state, &client);
            }
        });
    }

    // ------------------------------------------------------------ conectar
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let client = client.clone();
        ui.on_generate_qr(move || {
            let Some(ui) = weak.upgrade() else { return };
            let code = ui.get_user_code_text().trim().to_string();
            let lang = state.lock().map(|st| st.lang).unwrap_or(Lang::Pt);
            set_status(&ui, strings(lang).generating);
            #[cfg(feature = "demo")]
            {
                let _ = (&client, code);
                if let Ok(mut st) = state.lock() {
                    st.qr_content = Some("tuyaSmart--qrLogin?token=demo".into());
                }
                ui.set_qr_image(qr_image("tuyaSmart--qrLogin?token=demo"));
                ui.set_connect_step(1);
                set_status(&ui, "");
            }
            #[cfg(not(feature = "demo"))]
            {
                ui.set_busy(true);
                let weak2 = ui.as_weak();
                let state2 = state.clone();
                let client2 = client.clone();
                std::thread::spawn(move || {
                    let result = client2
                        .lock()
                        .unwrap()
                        .request_qr(&code)
                        .map_err(|e| e.to_string());
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak2.upgrade() {
                            ui.set_busy(false);
                            match result {
                                Ok(content) => {
                                    if let Ok(mut st) = state2.lock() {
                                        st.qr_content = Some(content.clone());
                                    }
                                    ui.set_qr_image(qr_image(&content));
                                    ui.set_connect_step(1);
                                    set_status(&ui, "");
                                    if let Ok(mut st) = state2.lock() {
                                        st.user_code.clear();
                                    }
                                    ui.set_user_code_text("".into());
                                }
                                Err(msg) => set_status(&ui, &msg),
                            }
                        }
                    });
                });
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        let client = client.clone();
        ui.on_confirm_qr(move || {
            let Some(ui) = weak.upgrade() else { return };
            let lang = state.lock().map(|s| s.lang).unwrap_or(Lang::Pt);
            set_status(&ui, strings(lang).validating);
            #[cfg(feature = "demo")]
            {
                let _ = &client;
                if let Ok(mut st) = state.lock() {
                    st.connected = true;
                    st.devices = demo_devices();
                    apply_strings(&ui, &st);
                    refresh_models(&ui, &st);
                }
                ui.set_connect_step(0);
                ui.set_page(0);
                set_status(&ui, "");
            }
            #[cfg(not(feature = "demo"))]
            spawn_job(&ui, &state, &client, move |client, st| {
                let session = client
                    .confirm_qr()
                    .map_err(|e| format!("{} ({e})", strings(st.lang).failed))?;
                store::save_session(&session)
                    .map_err(|e| format!("{} ({e})", strings(st.lang).failed))?;
                st.connected = true;
                if let Ok((devices, home_name)) = client.devices() {
                    store::save_devices_cache(&devices);
                    if let Some(name) = &home_name {
                        store::save_home_name(name);
                        st.home_name = Some(name.clone());
                    }
                    st.devices = devices;
                }
                Ok(String::new())
            });
            #[cfg(not(feature = "demo"))]
            {
                // A troca de página acontece quando a sessão confirma;
                // o status limpo e a barra expandida avisam na tela.
                let weak2 = ui.as_weak();
                let state2 = state.clone();
                std::thread::spawn(move || {
                    for _ in 0..120 {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                        if state2.lock().map(|s| s.connected).unwrap_or(false) {
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = weak2.upgrade() {
                                    ui.set_connect_step(0);
                                    ui.set_page(0);
                                }
                            });
                            break;
                        }
                    }
                });
            }
        });
    }
    {
        let weak = ui.as_weak();
        ui.on_connect_back(move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_connect_step(0);
                set_status(&ui, "");
            }
        });
    }

    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_save_qr(move || {
            let Some(ui) = weak.upgrade() else { return };
            let (content, lang) = state
                .lock()
                .map(|st| (st.qr_content.clone(), st.lang))
                .unwrap_or((None, Lang::Pt));
            let s = strings(lang);
            let Some(content) = content else {
                set_status(&ui, s.failed);
                return;
            };
            let result = qr_png_bytes(&content).and_then(|bytes| {
                #[cfg(target_os = "android")]
                {
                    keystore::save_png_to_gallery(&bytes, "Larin-QR.png").map_err(|e| e.to_string())
                }
                #[cfg(not(target_os = "android"))]
                {
                    let dir = std::env::var("HOME")
                        .map(|h| std::path::PathBuf::from(h).join("Pictures"))
                        .unwrap_or_else(|_| store::data_dir());
                    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                    std::fs::write(dir.join("Larin-QR.png"), &bytes).map_err(|e| e.to_string())
                }
            });
            match result {
                Ok(()) => set_status(&ui, s.qr_saved),
                Err(e) => set_status(&ui, &format!("{} ({e})", s.failed)),
            }
        });
    }

    // ------------------------------------------------------------ ajustes
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_glass_set(move |glass| {
            if let Some(ui) = weak.upgrade() {
                if let Ok(mut st) = state.lock() {
                    st.prefs.glass = glass;
                    store::save_prefs(&st.prefs);
                    apply_strings(&ui, &st);
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_oled_toggle(move || {
            if let Some(ui) = weak.upgrade() {
                if let Ok(mut st) = state.lock() {
                    st.prefs.oled = !st.prefs.oled;
                    store::save_prefs(&st.prefs);
                    apply_strings(&ui, &st);
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_language_cycle(move || {
            if let Some(ui) = weak.upgrade() {
                if let Ok(mut st) = state.lock() {
                    st.prefs.lang = match st.prefs.lang.as_deref() {
                        None => Some("pt".into()),
                        Some("pt") => Some("en".into()),
                        Some("en") => Some("es".into()),
                        _ => None,
                    };
                    st.lang = st
                        .prefs
                        .lang
                        .as_deref()
                        .map(Lang::from_code)
                        .unwrap_or_else(system_lang);
                    store::save_prefs(&st.prefs);
                    apply_strings(&ui, &st);
                    refresh_models(&ui, &st);
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_disconnect(move || {
            if let Some(ui) = weak.upgrade() {
                if let Ok(mut st) = state.lock() {
                    let s = strings(st.lang);
                    ui.set_confirm_title(s.disconnect.into());
                    ui.set_confirm_body(s.disconnect_confirm.into());
                    st.pending = Some(Pending::Disconnect);
                    ui.set_confirm_open(true);
                }
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_update_check(move || {
            if let Some(ui) = weak.upgrade() {
                let lang = state.lock().map(|s| s.lang).unwrap_or(Lang::Pt);
                set_status(&ui, strings(lang).refreshing);
                let weak2 = ui.as_weak();
                std::thread::spawn(move || {
                    let msg = check_update(lang);
                    let _ = slint::invoke_from_event_loop(move || {
                        if let Some(ui) = weak2.upgrade() {
                            set_status(&ui, &msg);
                        }
                    });
                });
            }
        });
    }
    {
        let weak = ui.as_weak();
        let state = state.clone();
        ui.on_support(move || {
            if let Some(ui) = weak.upgrade() {
                let lang = state.lock().map(|s| s.lang).unwrap_or(Lang::Pt);
                set_status(&ui, strings(lang).support_unavailable);
            }
        });
    }

    ui.run()
}

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: slint::android::AndroidApp) {
    if let Some(path) = app.internal_data_path() {
        store::set_data_dir(path);
    }
    store::ANDROID_VM.store(
        app.vm_as_ptr() as usize,
        std::sync::atomic::Ordering::SeqCst,
    );
    store::ANDROID_ACTIVITY.store(
        app.activity_as_ptr() as usize,
        std::sync::atomic::Ordering::SeqCst,
    );
    if slint::android::init(app).is_err() {
        return;
    }
    let _ = std::panic::catch_unwind(run);
}

// O Skia precompilado do Slint referencia std::__ndk1::__hash_memory,
// simbolo do libc++ de NDK mais novo que o local, e o dlopen falhava
// ao abrir sem ele, mesmo defeito provado no RustFin em 2026-12-23.
// Definir o simbolo aqui resolve dentro da propria biblioteca.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "C" fn _ZNSt6__ndk113__hash_memoryEPKvm(ptr: *const u8, len: usize) -> usize {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for i in 0..len {
        let byte = unsafe { *ptr.add(i) };
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash ^= hash >> 33;
    hash = hash.wrapping_mul(0xff51_afd7_ed55_8ccd);
    hash ^= hash >> 33;
    hash as usize
}
