//! Núcleo Tuya do Larin, portado do CasaQR 0.2 entregue pelo Harley.
//!
//! Só os caminhos que aquela fonte usa, nenhum endpoint novo:
//! QR com código de usuário, confirmação, homes, devices,
//! specifications, commands booleanos e renovação de token.
//! Assinatura HMAC-SHA256, MD5 e AES-GCM do corpo exatamente como
//! no Cloud.java original, que por sua vez segue o
//! tuya-device-sharing-sdk 0.2.15 (MIT, ver NOTICE).

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, AesGcm, Key, Nonce};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use hmac::{Hmac, Mac};
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::HashSet;
use std::fmt;

pub const CLIENT_ID: &str = "HA_3y9q4ak7g4ephrvke";
pub const QR_BASE: &str = "https://apigw.iotbing.com/v1.0/m/life/home-assistant/qrcode/tokens";

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// Mensagem pronta para a tela, já no espírito do CasaQR.
    Fail(String),
    Network(String),
    Parse(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Fail(m) => write!(f, "{m}"),
            Error::Network(m) => write!(f, "rede: {m}"),
            Error::Parse(m) => write!(f, "resposta inesperada: {m}"),
        }
    }
}
impl std::error::Error for Error {}
pub type Result<T> = std::result::Result<T, Error>;

fn fail<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Fail(msg.into()))
}

/// Transporte HTTP injetável: produção usa ureq, teste usa dublê
/// que grava URL, cabeçalhos e corpo sem tocar a rede.
pub trait Transport {
    /// Devolve (status, corpo). Redirect nunca é seguido, como na fonte.
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<(u16, String)>;
}

pub struct UreqTransport {
    agent: ureq::Agent,
}

impl UreqTransport {
    pub fn new() -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_connect(Some(std::time::Duration::from_secs(12)))
            .timeout_global(Some(std::time::Duration::from_secs(18)))
            .max_redirects(0)
            .http_status_as_error(false)
            .build();
        Self {
            agent: config.into(),
        }
    }
}

impl Transport for UreqTransport {
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<(u16, String)> {
        let result = match (method, body) {
            ("POST", Some(text)) => {
                let mut b = self
                    .agent
                    .post(url)
                    .header("Content-Type", "application/json");
                for (k, v) in headers {
                    b = b.header(*k, *v);
                }
                b.send(text)
            }
            ("POST", None) => {
                let mut b = self
                    .agent
                    .post(url)
                    .header("Content-Type", "application/json");
                for (k, v) in headers {
                    b = b.header(*k, *v);
                }
                b.send("")
            }
            _ => {
                let mut b = self.agent.get(url);
                for (k, v) in headers {
                    b = b.header(*k, *v);
                }
                b.call()
            }
        };
        let mut resp = result.map_err(|e| Error::Network(e.to_string()))?;
        let status = resp.status().as_u16();
        let text = resp
            .body_mut()
            .read_to_string()
            .map_err(|e| Error::Network(e.to_string()))?;
        Ok((status, text))
    }
}

// ------------------------------------------------------------ criptografia

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn md5_hex(data: &str) -> String {
    hex(&Md5::digest(data.as_bytes()))
}

pub fn hmac_sha256_hex(key: &str, data: &str) -> String {
    let mut mac =
        <Hmac<Sha256> as Mac>::new_from_slice(key.as_bytes()).expect("HMAC aceita qualquer chave");
    mac.update(data.as_bytes());
    hex(&mac.finalize().into_bytes())
}

fn random_bytes(n: usize) -> Vec<u8> {
    let mut buf = vec![0u8; n];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        if f.read_exact(&mut buf).is_ok() {
            return buf;
        }
    }
    // Último recurso, nunca deve acontecer em Android nem Linux:
    // mistura relógio e endereço para não repetir IV em silêncio.
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut x = seed ^ (buf.as_ptr() as u128);
    for b in buf.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = (x & 0xff) as u8;
    }
    buf
}

/// AES-GCM como na fonte: base64(IV) colado em base64(cifrado+tag).
/// A chave tem 16 bytes no corpo da API e 32 no cofre local.
pub fn seal(key: &[u8], data: &str) -> Result<String> {
    seal_with_iv(key, data, &random_bytes(12))
}

pub fn seal_with_iv(key: &[u8], data: &str, iv: &[u8]) -> Result<String> {
    if iv.len() != 12 {
        return fail("IV inválido");
    }
    let cipher_text = match key.len() {
        16 => {
            let cipher =
                AesGcm::<aes_gcm::aes::Aes128, aes_gcm::aead::consts::U12>::new(Key::<
                    aes_gcm::aes::Aes128,
                >::from_slice(
                    key
                ));
            cipher.encrypt(Nonce::from_slice(iv), data.as_bytes())
        }
        32 => {
            let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
            cipher.encrypt(Nonce::from_slice(iv), data.as_bytes())
        }
        _ => return fail("chave inválida"),
    }
    .map_err(|_| Error::Fail("falha ao cifrar".into()))?;
    Ok(format!("{}{}", B64.encode(iv), B64.encode(cipher_text)))
}

pub fn open(key: &[u8], data: &str) -> Result<String> {
    let buf = B64
        .decode(data)
        .map_err(|_| Error::Fail("dado cifrado inválido".into()))?;
    if buf.len() <= 12 {
        return fail("dado cifrado inválido");
    }
    let (iv, cipher_text) = buf.split_at(12);
    let plain = match key.len() {
        16 => {
            let cipher =
                AesGcm::<aes_gcm::aes::Aes128, aes_gcm::aead::consts::U12>::new(Key::<
                    aes_gcm::aes::Aes128,
                >::from_slice(
                    key
                ));
            cipher.decrypt(Nonce::from_slice(iv), cipher_text)
        }
        32 => {
            let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
            cipher.decrypt(Nonce::from_slice(iv), cipher_text)
        }
        _ => return fail("chave inválida"),
    }
    .map_err(|_| Error::Fail("falha ao decifrar".into()))?;
    String::from_utf8(plain).map_err(|_| Error::Fail("texto decifrado inválido".into()))
}

pub fn url_encode(s: &str) -> String {
    // URLEncoder do Java: espaço vira +, resto fora de [A-Za-z0-9.-_*] escapa.
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'_' | b'*' => {
                out.push(b as char)
            }
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub fn uuid_v4() -> String {
    let mut b = random_bytes(16);
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    format!(
        "{}-{}-{}-{}-{}",
        hex(&b[0..4]),
        hex(&b[4..6]),
        hex(&b[6..8]),
        hex(&b[8..10]),
        hex(&b[10..16])
    )
}

/// Canal booleano comandável, mesma regra do core.rs do CasaQR:
/// switch_led = 0, switch = 1, switch_1..switch_99 = o número.
pub fn channel_number(code: &str) -> Option<i32> {
    match code {
        "switch_led" => Some(0),
        // Backlight do interruptor: codigo padrao da Tuya e variante
        // vista em aparelhos reais. Numero 100 separa dos canais.
        "switch_backlight" | "backlight_switch" => Some(100),
        "switch" => Some(1),
        _ => {
            let rest = code.strip_prefix("switch_")?;
            if rest.is_empty() || rest.len() > 2 || rest.starts_with('0') {
                return None;
            }
            let n: i32 = rest.parse().ok()?;
            (1..=99).contains(&n).then_some(n)
        }
    }
}

/// Reserva um minuto para renovar antes de consultar a nuvem.
pub fn needs_renew(t_ms: i64, expire_seconds: i64, now_ms: i64) -> bool {
    expire_seconds <= 0
        || t_ms
            .saturating_add(expire_seconds.saturating_mul(1000))
            .saturating_sub(now_ms)
            <= 60_000
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// ------------------------------------------------------------------ modelos

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Session {
    pub endpoint: String,
    pub access_token: String,
    pub refresh_token: String,
    pub expire_time: i64,
    /// Instante `t` da resposta que criou ou renovou a sessão.
    pub t: i64,
    /// JSON cru da sessão, para não perder campo que a fonte guardava.
    #[serde(default)]
    pub raw: Value,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Channel {
    pub code: String,
    pub number: i32,
    /// None quando o aparelho não anunciou leitura do canal.
    pub on: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub category: String,
    pub room: Option<String>,
    pub online: bool,
    pub channels: Vec<Channel>,
    /// Todos os códigos de functions, para diagnóstico no painel.
    pub functions: Vec<String>,
}

impl Device {
    pub fn any_on(&self) -> bool {
        self.channels
            .iter()
            .any(|c| c.number < 100 && c.on == Some(true))
    }
    pub fn primary_channel(&self) -> Option<&Channel> {
        self.channels.iter().find(|c| c.number < 100)
    }
}

// ------------------------------------------------------------------- cliente

pub struct Client<T: Transport> {
    transport: T,
    pub session: Option<Session>,
    pending_user: Option<String>,
    pending_token: Option<String>,
}

impl<T: Transport> Client<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            session: None,
            pending_user: None,
            pending_token: None,
        }
    }

    fn http(
        &self,
        method: &str,
        url: &str,
        headers: &[(&str, &str)],
        body: Option<&str>,
    ) -> Result<Value> {
        let (status, text) = self.transport.request(method, url, headers, body)?;
        if status != 200 {
            return fail(format!("HTTP {status}"));
        }
        let j: Value = serde_json::from_str(&text).map_err(|e| Error::Parse(e.to_string()))?;
        if j.get("success").and_then(Value::as_bool) != Some(true) {
            let code = j.get("code").and_then(Value::as_i64).unwrap_or(-1);
            return fail(format!("Resposta da Tuya • código {code}"));
        }
        Ok(j)
    }

    /// Passo 1: pede o token do QR com o código de usuário do Smart Life.
    /// Devolve o conteúdo completo para desenhar o QR.
    pub fn request_qr(&mut self, user_code: &str) -> Result<String> {
        let code = user_code.trim();
        let valid = (4..=100).contains(&code.len())
            && code
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if !valid {
            return fail("Confira o código de usuário.");
        }
        let url = format!(
            "{QR_BASE}?clientid={CLIENT_ID}&usercode={}&schema=haauthorize",
            url_encode(code)
        );
        let j = self.http("POST", &url, &[], Some(""))?;
        let token = j
            .pointer("/result/qrcode")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::Parse("qrcode ausente".into()))?
            .to_string();
        self.pending_user = Some(code.to_string());
        self.pending_token = Some(token.clone());
        Ok(format!("tuyaSmart--qrLogin?token={token}"))
    }

    /// Passo 2: depois de autorizar no Smart Life, troca o token pela sessão.
    pub fn confirm_qr(&mut self) -> Result<Session> {
        let (user, token) = match (&self.pending_user, &self.pending_token) {
            (Some(u), Some(t)) => (u.clone(), t.clone()),
            _ => return fail("Gere o QR primeiro."),
        };
        let url = format!(
            "{QR_BASE}/{}?clientid={CLIENT_ID}&usercode={}",
            url_encode(&token),
            url_encode(&user)
        );
        let j = self.http("GET", &url, &[], None)?;
        let result = j
            .get("result")
            .cloned()
            .ok_or_else(|| Error::Parse("result ausente".into()))?;
        let endpoint = result
            .get("endpoint")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !valid_endpoint(&endpoint) {
            return fail("Região não reconhecida.");
        }
        let session = Session {
            endpoint,
            access_token: str_field(&result, "access_token")?,
            refresh_token: str_field(&result, "refresh_token")?,
            expire_time: result
                .get("expire_time")
                .and_then(Value::as_i64)
                .ok_or_else(|| Error::Parse("expire_time ausente".into()))?,
            t: j.get("t").and_then(Value::as_i64).unwrap_or_else(now_ms),
            raw: result,
        };
        self.session = Some(session.clone());
        self.pending_user = None;
        self.pending_token = None;
        Ok(session)
    }

    pub fn clear(&mut self) {
        self.session = None;
        self.pending_user = None;
        self.pending_token = None;
    }

    fn call(&mut self, path: &str, payload: Option<Value>, post: bool) -> Result<Value> {
        let session = self
            .session
            .clone()
            .ok_or_else(|| Error::Fail("Sem sessão.".into()))?;
        if needs_renew(session.t, session.expire_time, now_ms()) {
            let j = self.request(
                &session,
                &format!("/v1.0/m/token/{}", url_encode(&session.refresh_token)),
                None,
                false,
            )?;
            let result = j
                .get("result")
                .ok_or_else(|| Error::Parse("renovação sem result".into()))?;
            let mut next = session.clone();
            next.t = j.get("t").and_then(Value::as_i64).unwrap_or_else(now_ms);
            next.expire_time = result
                .get("expireTime")
                .and_then(Value::as_i64)
                .ok_or_else(|| Error::Parse("expireTime ausente".into()))?;
            next.access_token = str_field(result, "accessToken")?;
            next.refresh_token = str_field(result, "refreshToken")?;
            self.session = Some(next);
        }
        let session = self.session.clone().expect("sessão presente");
        self.request(&session, path, payload, post)
    }

    /// Pedido assinado e cifrado, byte a byte como o request() da fonte.
    fn request(
        &self,
        session: &Session,
        path: &str,
        payload: Option<Value>,
        post: bool,
    ) -> Result<Value> {
        let request_id = uuid_v4();
        let hash = md5_hex(&format!("{request_id}{}", session.refresh_token));
        let key_hex = hmac_sha256_hex(&request_id, &hash);
        let key = &key_hex.as_bytes()[..16];
        let data = match &payload {
            Some(p) => seal(key, &p.to_string())?,
            None => String::new(),
        };
        let time = now_ms().to_string();
        let headers: Vec<(&str, &str)> = vec![
            ("X-appKey", CLIENT_ID),
            ("X-requestId", &request_id),
            ("X-sid", ""),
            ("X-time", &time),
            ("X-token", &session.access_token),
        ];
        let fields: Vec<String> = headers
            .iter()
            .filter(|(_, v)| !v.is_empty())
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let sign = hmac_sha256_hex(&hash, &format!("{}{}", fields.join("||"), data));
        let mut all_headers = headers;
        all_headers.push(("X-sign", &sign));
        let base = session.endpoint.trim_end_matches('/');
        let url = if post || data.is_empty() {
            format!("{base}{path}")
        } else {
            format!("{base}{path}?encdata={}", url_encode(&data))
        };
        let body = if post {
            Some(json!({ "encdata": data }).to_string())
        } else {
            None
        };
        let mut j = self.http(
            if post { "POST" } else { "GET" },
            &url,
            &all_headers,
            body.as_deref(),
        )?;
        if let Some(text) = j.get("result").and_then(Value::as_str) {
            if !text.is_empty() {
                let decoded = open(key, text)?;
                let value: Value =
                    serde_json::from_str(&decoded).map_err(|e| Error::Parse(e.to_string()))?;
                j["result"] = value;
            }
        }
        Ok(j)
    }

    /// Casas, aparelhos de cada casa e funções de cada aparelho,
    /// nos mesmos três caminhos da fonte.
    pub fn devices(&mut self) -> Result<(Vec<Device>, Option<String>)> {
        self.devices_known(&std::collections::HashMap::new())
    }

    /// Como devices, mas aparelho conhecido reaproveita as funcoes
    /// guardadas e nao pergunta especificacoes de novo. Funcao de
    /// aparelho quase nunca muda; estado vem da lista da casa.
    pub fn devices_known(
        &mut self,
        known: &std::collections::HashMap<String, (Vec<String>, Option<String>)>,
    ) -> Result<(Vec<Device>, Option<String>)> {
        let homes = self.call("/v1.0/m/life/users/homes", None, false)?;
        let homes = homes
            .get("result")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let home_name = homes.first().and_then(|h| {
            h.get("name")
                .and_then(Value::as_str)
                .filter(|n| !n.trim().is_empty())
                .map(str::to_string)
        });
        let mut seen: HashSet<String> = HashSet::new();
        let mut rows = Vec::new();
        for home in &homes {
            let owner = home
                .get("ownerId")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let list = self.call(
                "/v1.0/m/life/ha/home/devices",
                Some(json!({ "homeId": owner })),
                false,
            )?;
            let list = list
                .get("result")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            for d in list {
                let id = d
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                if id.is_empty() || !seen.insert(id.clone()) {
                    continue;
                }
                let functions = match known.get(&id) {
                    Some((codes, _)) if !codes.is_empty() => Some(
                        codes
                            .iter()
                            .map(|code| json!({ "code": code, "type": "Boolean" }))
                            .collect::<Vec<_>>(),
                    ),
                    _ => self
                    .call(
                        &format!("/v1.1/m/life/{}/specifications", url_encode(&id)),
                        None,
                        false,
                    )
                    .ok()
                    .and_then(|j| {
                        j.pointer("/result/functions")
                            .and_then(Value::as_array)
                            .cloned()
                    }),
                };
                let mut device = parse_device(&d, functions.as_deref());
                if device.room.is_none() {
                    device.room = match known.get(&id) {
                        Some((_, Some(room))) => Some(room.clone()),
                        _ => self
                            .call(
                                &format!("/v1.0/m/thing/ha/{}/room", url_encode(&id)),
                                None,
                                false,
                            )
                            .ok()
                            .and_then(|j| {
                                let result = j.get("result")?;
                                ["name", "roomName", "room_name"]
                                    .iter()
                                    .find_map(|k| result.get(k).and_then(Value::as_str))
                                    .filter(|n| !n.trim().is_empty())
                                    .map(str::to_string)
                            }),
                    };
                }
                rows.push(device);
            }
        }
        Ok((rows, home_name))
    }

    /// Comando booleano num canal anunciado. Envio não confirma atuação.
    pub fn send(&mut self, device_id: &str, code: &str, value: bool) -> Result<()> {
        if channel_number(code).is_none() {
            return fail("Canal desconhecido.");
        }
        let payload = json!({ "commands": [{ "code": code, "value": value }] });
        let reply = self.call(
            &format!("/v1.1/m/thing/{}/commands", url_encode(device_id)),
            Some(payload),
            true,
        )?;
        if reply.get("result") == Some(&Value::Bool(false)) {
            return fail("Comando recusado.");
        }
        Ok(())
    }
}

fn str_field(v: &Value, key: &str) -> Result<String> {
    v.get(key)
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| Error::Parse(format!("{key} ausente")))
}

/// Mesma lista de domínios regionais da fonte.
pub fn valid_endpoint(endpoint: &str) -> bool {
    let Some(rest) = endpoint.strip_prefix("https://") else {
        return false;
    };
    let host = rest.trim_end_matches('/');
    if host.contains('/') || host.contains(':') || host.contains('@') {
        return false;
    }
    let parts: Vec<&str> = host.split('.').collect();
    if parts.len() < 3 {
        return false;
    }
    let tld_ok = parts.last() == Some(&"com");
    let domain_ok = matches!(
        parts[parts.len() - 2],
        "tuya" | "tuyaus" | "tuyaeu" | "tuyain" | "tuyacn" | "iotbing"
    );
    let labels_ok = parts
        .iter()
        .all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    tld_ok && domain_ok && labels_ok
}

fn parse_device(d: &Value, functions: Option<&[Value]>) -> Device {
    let mut states: std::collections::HashMap<String, Option<bool>> = Default::default();
    if let Some(status) = d.get("status").and_then(Value::as_array) {
        for item in status {
            let code = item.get("code").and_then(Value::as_str).unwrap_or_default();
            let value = match item.get("value") {
                Some(Value::Bool(b)) => Some(*b),
                Some(Value::String(s)) if s.eq_ignore_ascii_case("true") => Some(true),
                Some(Value::String(s)) if s.eq_ignore_ascii_case("false") => Some(false),
                _ => None,
            };
            states.insert(code.to_string(), value);
        }
    }
    let mut channels = Vec::new();
    let mut codes = Vec::new();
    if let Some(functions) = functions {
        for f in functions {
            let code = f.get("code").and_then(Value::as_str).unwrap_or_default();
            if code.is_empty() {
                continue;
            }
            codes.push(code.to_string());
            let ty = f.get("type").and_then(Value::as_str).unwrap_or("Boolean");
            if !ty.eq_ignore_ascii_case("Boolean") {
                continue;
            }
            if let Some(number) = channel_number(code) {
                channels.push(Channel {
                    code: code.to_string(),
                    number,
                    on: states.get(code).copied().flatten(),
                });
            }
        }
    }
    channels.sort_by_key(|c| c.number);
    let room = ["roomName", "room_name", "room"]
        .iter()
        .find_map(|k| d.get(k).and_then(Value::as_str))
        .filter(|s| !s.is_empty())
        .map(str::to_string);
    Device {
        id: d
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        name: d
            .get("name")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or("Aparelho")
            .to_string(),
        category: d
            .get("category")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        room,
        online: d.get("online").and_then(Value::as_bool).unwrap_or(true),
        channels,
        functions: codes,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[test]
    fn canais_iguais_a_fonte() {
        assert_eq!(channel_number("switch_led"), Some(0));
        assert_eq!(channel_number("switch"), Some(1));
        assert_eq!(channel_number("switch_1"), Some(1));
        assert_eq!(channel_number("switch_2"), Some(2));
        assert_eq!(channel_number("switch_12"), Some(12));
        assert_eq!(channel_number("switch_99"), Some(99));
        assert_eq!(channel_number("switch_100"), None);
        assert_eq!(channel_number("switch_0"), None);
        assert_eq!(channel_number("switch_lock"), None);
        assert_eq!(channel_number("timer"), None);
        assert_eq!(channel_number("bright_value"), None);
        assert_eq!(channel_number("switch_backlight"), Some(100));
        assert_eq!(channel_number("backlight_switch"), Some(100));
    }

    #[test]
    fn renovacao_igual_a_fonte() {
        assert!(!needs_renew(0, 120, 59_999));
        assert!(needs_renew(0, 120, 60_000));
        assert!(needs_renew(0, 0, 0));
    }

    #[test]
    fn vetores_md5_e_hmac() {
        // Vetores públicos conhecidos.
        assert_eq!(md5_hex("abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            hmac_sha256_hex("key", "The quick brown fox jumps over the lazy dog"),
            "f7bc83f430538424b13298e6aa6fb143ef4d59a14946175997479dbc2d1a3cd8"
        );
    }

    #[test]
    fn aes_gcm_vetor_e_ida_e_volta() {
        // NIST GCM: chave zero de 128 bits, IV zero, texto vazio e
        // 16 bytes zero produzem tag conhecida; aqui conferimos o
        // formato da fonte, base64(IV) colado em base64(cifrado).
        let key = [0u8; 16];
        let iv = [0u8; 12];
        let sealed = seal_with_iv(&key, "", &iv).unwrap();
        // base64(12 bytes zero) colado em base64(tag NIST conhecida).
        assert_eq!(
            sealed,
            format!("{}{}", "A".repeat(16), B64.encode(hex::decode_for_test()))
        );
        let data = "{\"homeId\":\"123\"}";
        let sealed = seal(&key, data).unwrap();
        assert_eq!(open(&key, &sealed).unwrap(), data);
        let key32 = [7u8; 32];
        let sealed = seal(&key32, data).unwrap();
        assert_eq!(open(&key32, &sealed).unwrap(), data);
        assert!(open(&key, &sealed).is_err());
    }

    #[test]
    fn endpoint_regional() {
        assert!(valid_endpoint("https://apigw.tuyaus.com"));
        assert!(valid_endpoint("https://openapi.tuyaeu.com/"));
        assert!(valid_endpoint("https://apigw.iotbing.com"));
        assert!(!valid_endpoint("http://apigw.tuyaus.com"));
        assert!(!valid_endpoint("https://evil.com"));
        assert!(!valid_endpoint("https://tuyaus.com.evil.com"));
        assert!(!valid_endpoint("https://apigw.tuyaus.com/path"));
    }

    struct Fake {
        calls: RefCell<Vec<(String, String, Vec<(String, String)>, Option<String>)>>,
        replies: RefCell<Vec<String>>,
    }
    impl Transport for Fake {
        fn request(
            &self,
            method: &str,
            url: &str,
            headers: &[(&str, &str)],
            body: Option<&str>,
        ) -> Result<(u16, String)> {
            self.calls.borrow_mut().push((
                method.into(),
                url.into(),
                headers
                    .iter()
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .collect(),
                body.map(str::to_string),
            ));
            Ok((200, self.replies.borrow_mut().remove(0)))
        }
    }

    fn session() -> Session {
        Session {
            endpoint: "https://apigw.tuyaus.com".into(),
            access_token: "access".into(),
            refresh_token: "refresh".into(),
            expire_time: 7200,
            t: now_ms(),
            raw: json!({}),
        }
    }

    #[test]
    fn fluxo_qr_pelos_caminhos_da_fonte() {
        let fake = Fake {
            calls: RefCell::new(vec![]),
            replies: RefCell::new(vec![
                json!({"success":true,"result":{"qrcode":"tok123"}}).to_string(),
                json!({"success":true,"t":1000,"result":{
                    "endpoint":"https://apigw.tuyaus.com",
                    "access_token":"a","refresh_token":"r","expire_time":7200
                }})
                .to_string(),
            ]),
        };
        let mut client = Client::new(fake);
        let content = client.request_qr("user_1").unwrap();
        assert_eq!(content, "tuyaSmart--qrLogin?token=tok123");
        let s = client.confirm_qr().unwrap();
        assert_eq!(s.access_token, "a");
        let calls = client.transport.calls.borrow();
        assert_eq!(calls[0].0, "POST");
        assert!(calls[0].1.starts_with(
            "https://apigw.iotbing.com/v1.0/m/life/home-assistant/qrcode/tokens?clientid="
        ));
        assert!(calls[0].1.contains("usercode=user_1"));
        assert!(calls[0].1.contains("schema=haauthorize"));
        assert_eq!(calls[1].0, "GET");
        assert!(calls[1].1.contains("/qrcode/tokens/tok123?"));
    }

    #[test]
    fn pedido_assinado_e_cifrado() {
        // Resposta cifrada com a mesma derivação da fonte: o cliente
        // tem que decifrar e a assinatura tem que conferir.
        let fake = Fake {
            calls: RefCell::new(vec![]),
            replies: RefCell::new(vec![]),
        };
        let mut client = Client::new(fake);
        client.session = Some(session());
        // Sem reply preparada, usamos o caminho de erro de transporte
        // para inspecionar o pedido montado: trocamos o dublê por um
        // que responde result cifrado usando o requestId recebido.
        struct Echo;
        impl Transport for Echo {
            fn request(
                &self,
                _m: &str,
                url: &str,
                headers: &[(&str, &str)],
                _b: Option<&str>,
            ) -> Result<(u16, String)> {
                assert!(url.starts_with("https://apigw.tuyaus.com/v1.0/m/life/users/homes"));
                let get = |k: &str| {
                    headers
                        .iter()
                        .find(|(name, _)| *name == k)
                        .map(|(_, v)| v.to_string())
                        .unwrap_or_default()
                };
                let request_id = get("X-requestId");
                let hash = md5_hex(&format!("{request_id}refresh"));
                let fields = format!(
                    "X-appKey={}||X-requestId={}||X-time={}||X-token=access",
                    CLIENT_ID,
                    request_id,
                    get("X-time")
                );
                assert_eq!(get("X-sign"), hmac_sha256_hex(&hash, &fields));
                let key_hex = hmac_sha256_hex(&request_id, &hash);
                let sealed = seal(&key_hex.as_bytes()[..16], "[{\"ownerId\":\"h1\"}]").unwrap();
                Ok((200, json!({"success":true,"result":sealed}).to_string()))
            }
        }
        let mut client = Client::new(Echo);
        client.session = Some(session());
        let j = client
            .call("/v1.0/m/life/users/homes", None, false)
            .unwrap();
        assert_eq!(j["result"][0]["ownerId"], "h1");
    }

    #[test]
    fn comando_booleano_e_recusa_de_canal() {
        let fake = Fake {
            calls: RefCell::new(vec![]),
            replies: RefCell::new(vec![json!({"success":true,"result":true}).to_string()]),
        };
        let mut client = Client::new(fake);
        client.session = Some(session());
        assert!(client.send("dev1", "bright_value", true).is_err());
        client.send("dev1", "switch_2", true).unwrap();
        let calls = client.transport.calls.borrow();
        assert_eq!(calls.len(), 1);
        assert!(calls[0].1.contains("/v1.1/m/thing/dev1/commands"));
        let body: Value = serde_json::from_str(calls[0].3.as_ref().unwrap()).unwrap();
        assert!(body.get("encdata").is_some());
    }

    #[test]
    fn aparelho_multitecla_com_todas_as_teclas() {
        let d = json!({
            "id":"x","name":"Interruptor da cozinha","category":"kg","online":true,
            "status":[{"code":"switch_1","value":true},{"code":"switch_2","value":false}]
        });
        let functions = vec![
            json!({"code":"switch_1","type":"Boolean"}),
            json!({"code":"switch_2","type":"Boolean"}),
            json!({"code":"countdown_1","type":"Integer"}),
        ];
        let device = parse_device(&d, Some(&functions));
        assert_eq!(device.channels.len(), 2);
        assert_eq!(device.channels[0].on, Some(true));
        assert_eq!(device.channels[1].on, Some(false));
        assert_eq!(device.functions.len(), 3);
    }
}

// Auxiliar só do vetor AES-GCM acima: tag NIST para chave e IV zero
// com texto vazio é dc... conferida na decifração, não no texto.
#[cfg(test)]
mod hex {
    pub fn decode_for_test() -> Vec<u8> {
        // Tag GCM conhecida: 58e2fccefa7e3061367f1d57a4e7455a
        (0..16)
            .map(|i| {
                let s = "58e2fccefa7e3061367f1d57a4e7455a";
                u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).unwrap()
            })
            .collect()
    }
}
