//! Smart Life QR "device sharing" login: scan, read the device list, revoke.
//!
//! No token refresh: a session lives for seconds here and is always revoked via [`run_and_revoke`].
//! Device keys and login tokens are parsed straight into `SecretString` fields (hand-written
//! visitors, no `serde_json::Value`, no `untagged`/`flatten`), so no JSON value of a secret exists.
//! Plain copies that remain (not wiped): the transport's reply string; `serde_json`'s scratch buffer
//! while it reads an escaped string; the `X-token` header string in `signed_call`; the `hash_key`
//! and `secret` strings derived from the refresh token; the request URLs, which carry the QR token
//! and the User Code.

use crate::CloudError;
use crate::crypto;
use crate::transport::{HttpRequest, Method, Transport};
use secrecy::{ExposeSecret, SecretString};
use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::{Value, json};
use std::fmt::Write as _;
use zeroize::Zeroizing;

pub const CLIENT_ID: &str = "HA_3y9q4ak7g4ephrvke";
pub const SCHEMA: &str = "haauthorize";
pub const LOGIN_HOST: &str = "apigw.iotbing.com";
/// Extend only with a host actually observed in a real login.
pub const ENDPOINT_HOST_SUFFIXES: &[&str] = &[
    "iotbing.com",
    "tuyaeu.com",
    "tuyaus.com",
    "tuyacn.com",
    "tuyain.com",
];

const TOKENS_PATH: &str = "/v1.0/m/life/home-assistant/qrcode/tokens";

pub struct UserCode(SecretString);

impl UserCode {
    /// # Errors
    /// `InvalidUserCode` unless the trimmed input is 1-32 ASCII alphanumerics.
    pub fn parse(s: &str) -> Result<Self, CloudError> {
        let s = s.trim();
        if (1..=32).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric()) {
            Ok(Self(s.to_owned().into()))
        } else {
            Err(CloudError::InvalidUserCode)
        }
    }
}

impl std::fmt::Debug for UserCode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("UserCode([REDACTED])")
    }
}

pub struct QrLogin {
    pub token: SecretString,
    pub qr_payload: SecretString,
}

impl QrLogin {
    #[cfg(test)]
    pub(crate) fn for_token(token: &str) -> Self {
        Self::new(token.to_owned().into())
    }

    fn new(token: SecretString) -> Self {
        let qr_payload = format!("tuyaSmart--qrLogin?token={}", token.expose_secret()).into();
        Self { token, qr_payload }
    }
}

impl std::fmt::Debug for QrLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("QrLogin([REDACTED])")
    }
}

pub struct Session {
    endpoint: String,
    terminal_id: SecretString,
    access_token: SecretString,
    refresh_token: SecretString,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Session {{ endpoint: {:?}, secrets: [REDACTED] }}",
            self.endpoint
        )
    }
}

impl Session {
    /// Host of the validated endpoint (not a secret).
    #[must_use]
    pub fn endpoint_host(&self) -> &str {
        self.endpoint
            .strip_prefix("https://")
            .unwrap_or(&self.endpoint)
    }
}

/// A device of the account. `local_key` is `Some` only when the cloud gave a usable (16 byte) key:
/// hubs and sub-devices have none and are listed, never selectable.
pub struct CloudDevice {
    pub id: String,
    pub name: String,
    pub category: String,
    pub product_name: String,
    pub online: bool,
    pub local_key: Option<SecretString>,
}

const MAX_DEVICES: usize = 200;
const MAX_FIELD_CHARS: usize = 128;
const LOCAL_KEY_LEN: usize = 16;

fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or_default()
        .chars()
        .take(MAX_FIELD_CHARS)
        .collect()
}

/// Reads a JSON string that passes `keep` straight into a `SecretString`; any other JSON is `None`.
struct SecretVisitor(fn(&str) -> bool);

/// Accepts every JSON type except a string/map/sequence by yielding `None`.
macro_rules! none_for_scalars {
    () => {
        fn visit_bool<E>(self, _: bool) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_i64<E>(self, _: i64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_u64<E>(self, _: u64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_f64<E>(self, _: f64) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
            while a.next_element::<IgnoredAny>()?.is_some() {}
            Ok(None)
        }
    };
}

impl<'de> Visitor<'de> for SecretVisitor {
    type Value = Option<SecretString>;
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("any JSON value")
    }
    fn visit_str<E>(self, v: &str) -> Result<Self::Value, E> {
        Ok((self.0)(v).then(|| SecretString::from(v.to_owned())))
    }
    fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
        Ok((self.0)(&v).then(|| SecretString::from(v)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
        while a.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(None)
    }
    none_for_scalars!();
}

fn key_of_16<'de, D: Deserializer<'de>>(d: D) -> Result<Option<SecretString>, D::Error> {
    d.deserialize_any(SecretVisitor(|k| k.len() == LOCAL_KEY_LEN))
}

fn non_empty<'de, D: Deserializer<'de>>(d: D) -> Result<Option<SecretString>, D::Error> {
    d.deserialize_any(SecretVisitor(|k| !k.is_empty()))
}

/// `local_key` as read from a device object: the key visitor, never a `Value`.
struct Key(Option<SecretString>);

impl<'de> Deserialize<'de> for Key {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        key_of_16(d).map(Self)
    }
}

/// One list entry. The last value of a duplicated key wins; an entry that is not an object, or has
/// no id (nothing to show or select), is `None`. The non-secret fields are read with the lenient
/// `text`/`as_bool` rules.
struct Entry(Option<CloudDevice>);

impl<'de> Deserialize<'de> for Entry {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Option<CloudDevice>;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("any JSON value")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Self::Value, A::Error> {
                let [mut id, mut name, mut category, mut product, mut online] =
                    [(); 5].map(|()| Value::Null);
                let mut local_key = None;
                while let Some(k) = a.next_key::<String>()? {
                    match k.as_str() {
                        "id" => id = a.next_value()?,
                        "name" => name = a.next_value()?,
                        "category" => category = a.next_value()?,
                        "product_name" => product = a.next_value()?,
                        "online" => online = a.next_value()?,
                        "local_key" => local_key = a.next_value::<Key>()?.0,
                        _ => {
                            a.next_value::<IgnoredAny>()?;
                        }
                    }
                }
                let id = text(&id);
                Ok((!id.is_empty()).then(|| CloudDevice {
                    id,
                    name: text(&name),
                    category: text(&category),
                    product_name: text(&product),
                    online: online.as_bool().unwrap_or(false),
                    local_key,
                }))
            }
            fn visit_str<E>(self, _: &str) -> Result<Self::Value, E> {
                Ok(None)
            }
            none_for_scalars!();
        }
        d.deserialize_any(V).map(Self)
    }
}

impl CloudDevice {
    #[must_use]
    pub fn is_light_strip(&self) -> bool {
        self.category == "dd"
    }
}

impl std::fmt::Debug for CloudDevice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CloudDevice")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("category", &self.category)
            .field("product_name", &self.product_name)
            .field("online", &self.online)
            .field("has_local_key", &self.local_key.is_some())
            .finish()
    }
}

fn pct_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn api_code(code: &Value) -> String {
    match code {
        // Server text reaches the logs: cap it and drop control characters.
        Value::String(s) => s.chars().filter(|c| !c.is_control()).take(32).collect(),
        Value::Number(n) => n.to_string(),
        _ => "unknown".to_owned(),
    }
}

fn parse_json(body: &str) -> Result<Value, CloudError> {
    serde_json::from_str(body).map_err(|_| CloudError::Decode)
}

/// The reply's non-secret envelope; the secret-bearing `result` is read apart by [`result_of`].
#[derive(Deserialize)]
struct Head {
    #[serde(default)]
    success: Value,
    #[serde(default)]
    code: Value,
}

/// Text that is not JSON is `Decode`; valid JSON that is not an object has no `success` (as before).
fn head(body: &str) -> Result<Head, CloudError> {
    serde_json::from_str::<IgnoredAny>(body).map_err(|_| CloudError::Decode)?;
    if !body.trim_start().starts_with('{') {
        return Ok(Head {
            success: Value::Null,
            code: Value::Null,
        });
    }
    serde_json::from_str(body).map_err(|_| CloudError::Decode)
}

/// Parses `result` straight into `T`; `None` when it is absent or null.
fn result_of<T: serde::de::DeserializeOwned>(body: &str) -> Result<Option<T>, CloudError> {
    #[derive(Deserialize)]
    struct Body<T> {
        result: Option<T>,
    }
    serde_json::from_str::<Body<T>>(body)
        .map(|b| b.result)
        .map_err(|_| CloudError::Decode)
}

#[derive(Deserialize)]
struct QrResult {
    #[serde(default, deserialize_with = "non_empty")]
    qrcode: Option<SecretString>,
}

#[derive(Deserialize)]
struct TokenResult {
    #[serde(default)]
    endpoint: Value,
    #[serde(default, deserialize_with = "non_empty")]
    terminal_id: Option<SecretString>,
    #[serde(default, deserialize_with = "non_empty")]
    access_token: Option<SecretString>,
    #[serde(default, deserialize_with = "non_empty")]
    refresh_token: Option<SecretString>,
}

/// Starts a login; show `qr_payload` as a QR code for the user to scan in Smart Life.
///
/// # Errors
/// Transport errors, `Api` when the cloud refuses, `Decode` on a malformed answer.
pub fn start_login(t: &dyn Transport, code: &UserCode) -> Result<QrLogin, CloudError> {
    let url = format!(
        "https://{LOGIN_HOST}{TOKENS_PATH}?clientid={CLIENT_ID}&usercode={}&schema={SCHEMA}",
        code.0.expose_secret()
    );
    let body = t.send(&HttpRequest {
        method: Method::Post,
        url,
        headers: vec![],
        body: None,
    })?;
    let h = head(&body)?;
    if h.success != true {
        return Err(CloudError::Api {
            code: api_code(&h.code),
        });
    }
    let token = result_of::<QrResult>(&body)?
        .and_then(|r| r.qrcode)
        .ok_or(CloudError::Decode)?;
    // The token goes into a URL path later: refuse anything that is not plain token characters.
    if !token
        .expose_secret()
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(CloudError::Decode);
    }
    Ok(QrLogin::new(token))
}

/// One poll request (cadence and deadline are the caller's). `None` until the user confirmed.
///
/// # Errors
/// Transport errors, `Decode`, and `EndpointNotAllowed` (the session is dropped, nothing more is sent).
pub fn poll_login(
    t: &dyn Transport,
    code: &UserCode,
    qr: &QrLogin,
) -> Result<Option<Session>, CloudError> {
    let url = format!(
        "https://{LOGIN_HOST}{TOKENS_PATH}/{}?clientid={CLIENT_ID}&usercode={}",
        qr.token.expose_secret(),
        code.0.expose_secret()
    );
    let body = t.send(&HttpRequest {
        method: Method::Get,
        url,
        headers: vec![],
        body: None,
    })?;
    if head(&body)?.success != true {
        return Ok(None);
    }
    let r = result_of::<TokenResult>(&body)?.ok_or(CloudError::Decode)?;
    let endpoint = validate_endpoint(r.endpoint.as_str().ok_or(CloudError::Decode)?)?;
    Ok(Some(Session {
        endpoint,
        terminal_id: r.terminal_id.ok_or(CloudError::Decode)?,
        access_token: r.access_token.ok_or(CloudError::Decode)?,
        refresh_token: r.refresh_token.ok_or(CloudError::Decode)?,
    }))
}

/// Accepts exactly `https://<host>[/]` with `host` equal to or a subdomain of an allowlisted suffix.
pub(crate) fn validate_endpoint(raw: &str) -> Result<String, CloudError> {
    let rest = raw
        .strip_prefix("https://")
        .ok_or(CloudError::EndpointNotAllowed)?;
    let host = rest.strip_suffix('/').unwrap_or(rest).to_ascii_lowercase();
    let well_formed = !host.is_empty()
        && host
            .split('.')
            .all(|l| !l.is_empty() && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'));
    let allowed = ENDPOINT_HOST_SUFFIXES
        .iter()
        .any(|s| host == *s || host.ends_with(&format!(".{s}")));
    if well_formed && allowed {
        Ok(format!("https://{host}"))
    } else {
        Err(CloudError::EndpointNotAllowed)
    }
}

fn uuid_v4() -> Result<String, CloudError> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b).map_err(|_| CloudError::Crypto)?;
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = b.iter().fold(String::new(), |mut s, x| {
        let _ = write!(s, "{x:02x}");
        s
    });
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &h[..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..]
    ))
}

fn now_ms() -> Result<String, CloudError> {
    let d = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| CloudError::Crypto)?;
    Ok(d.as_millis().to_string())
}

/// Encrypted, signed call. `payload` is the serialized JSON of the query params (GET) or body (POST).
fn signed_call(
    t: &dyn Transport,
    s: &Session,
    method: Method,
    path: &str,
    payload: Option<&str>,
) -> Result<Zeroizing<String>, CloudError> {
    let rid = uuid_v4()?;
    let hash_key = crypto::hash_key(&rid, s.refresh_token.expose_secret());
    let secret = crypto::secret(&rid, &hash_key);
    let enc = match payload {
        Some(p) => crypto::encrypt_request(p, &secret, &crypto::random_nonce()?)?,
        None => String::new(),
    };
    let (query_enc, body_enc) = match method {
        Method::Get => (enc.as_str(), ""),
        Method::Post => ("", enc.as_str()),
    };
    let time = now_ms()?;
    let token = s.access_token.expose_secret();
    let sign = crypto::sign(
        &hash_key,
        &[
            ("X-appKey", CLIENT_ID),
            ("X-requestId", &rid),
            ("X-sid", ""),
            ("X-time", &time),
            ("X-token", token),
        ],
        query_enc,
        body_enc,
    );
    let mut url = format!("{}{path}", s.endpoint);
    if !query_enc.is_empty() {
        url.push_str("?encdata=");
        url.push_str(&pct_encode(query_enc));
    }
    let mut headers: Vec<(String, String)> = [
        ("X-appKey", CLIENT_ID),
        ("X-requestId", &rid),
        ("X-sid", ""),
        ("X-time", &time),
        ("X-token", token),
        ("X-sign", &sign),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_owned(), v.to_owned()))
    .collect();
    let body = if body_enc.is_empty() {
        None
    } else {
        headers.push(("Content-Type".into(), "application/json".into()));
        Some(json!({ "encdata": body_enc }).to_string())
    };
    let v = parse_json(&t.send(&HttpRequest {
        method,
        url,
        headers,
        body,
    })?)?;
    if v["success"] != true {
        return Err(CloudError::Api {
            code: api_code(&v["code"]),
        });
    }
    match &v["result"] {
        Value::String(enc) => crypto::decrypt_response(enc, &secret),
        _ => Ok(Zeroizing::new("null".to_owned())),
    }
}

/// Lists the devices of every home of the account.
///
/// # Errors
/// Transport, `Api`, `Crypto`, or `Decode` (the list itself is malformed; a bad device is skipped or listed unusable).
pub fn list_devices(t: &dyn Transport, s: &Session) -> Result<Vec<CloudDevice>, CloudError> {
    let homes = parse_json(&signed_call(
        t,
        s,
        Method::Get,
        "/v1.0/m/life/users/homes",
        None,
    )?)?;
    let mut out = Vec::new();
    for home in homes.as_array().ok_or(CloudError::Decode)? {
        let home_id = match &home["ownerId"] {
            Value::String(x) if !x.is_empty() => x.clone(),
            Value::Number(n) => n.to_string(),
            _ => return Err(CloudError::Decode),
        };
        let devs = signed_call(
            t,
            s,
            Method::Get,
            "/v1.0/m/life/ha/home/devices",
            Some(&json!({ "homeId": home_id }).to_string()),
        )?;
        let devs: Vec<Entry> = serde_json::from_str(&devs).map_err(|_| CloudError::Decode)?;
        let room = MAX_DEVICES.saturating_sub(out.len());
        out.extend(devs.into_iter().filter_map(|e| e.0).take(room));
    }
    Ok(out)
}

/// Revokes the session on the cloud side; consumes it so it cannot be reused.
///
/// # Errors
/// Transport, `Api`, or `Crypto` errors; the caller should tell the user the session may still be live.
#[allow(clippy::needless_pass_by_value)] // taking the session by value is the point: no reuse after revoke
pub fn revoke(t: &dyn Transport, s: Session) -> Result<(), CloudError> {
    #[derive(serde::Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Expire<'a> {
        access_token: &'a str,
        terminal_id: &'a str,
    }
    let body = Zeroizing::new(
        serde_json::to_string(&Expire {
            access_token: s.access_token.expose_secret(),
            terminal_id: s.terminal_id.expose_secret(),
        })
        .map_err(|_| CloudError::Crypto)?,
    );
    signed_call(
        t,
        &s,
        Method::Post,
        "/v1.0/m/token/terminal/expire",
        Some(&body),
    )
    .map(|_| ())
}

/// Runs `f`, then always revokes. A failed revoke is reported even if `f` succeeded
/// (the caller then knows the session may be alive); `f`'s error wins otherwise.
///
/// # Errors
/// Whatever `f` or `revoke` returned.
pub fn run_and_revoke<T>(
    t: &dyn Transport,
    s: Session,
    f: impl FnOnce(&dyn Transport, &Session) -> Result<T, CloudError>,
) -> Result<T, CloudError> {
    let result = f(t, &s);
    let revoked = revoke(t, s);
    let value = result?;
    revoked.map(|()| value)
}
