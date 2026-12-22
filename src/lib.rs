mod history;
mod render;
mod store;

use history::History;
use lnbits::extension::{host, utils_currencies};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

wit_bindgen::generate!({path:"wasm/gertybox.wit",world:"gertybox"});

struct Gertybox;

#[derive(Debug)]
struct Error(u16, &'static str);
type Outcome<T> = Result<T, Error>;

impl From<serde_json::Error> for Error {
    fn from(_: serde_json::Error) -> Self {
        Self(500, "Invalid stored display data.")
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
enum Profile {
    #[serde(rename = "epaper_960x540")]
    Epaper960,
    #[serde(rename = "epaper_800x480")]
    Epaper800,
    #[serde(rename = "colour_480x320")]
    Colour320,
    #[serde(rename = "colour_480x272")]
    Colour272,
    #[serde(rename = "colour_240x240")]
    Colour240,
}

impl Profile {
    fn size(self) -> (usize, usize) {
        match self {
            Self::Epaper960 => (960, 540),
            Self::Epaper800 => (800, 480),
            Self::Colour320 => (480, 320),
            Self::Colour272 => (480, 272),
            Self::Colour240 => (240, 240),
        }
    }

    fn mono(self) -> bool {
        matches!(self, Self::Epaper960 | Self::Epaper800)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
enum Screen {
    #[serde(rename = "fun_satoshi_quotes")]
    Quote,
    #[serde(rename = "fun_exchange_market_rate")]
    Price,
    #[serde(rename = "wallet_history")]
    Wallet,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Settings {
    name: String,
    origin: String,
    profile: Profile,
    refresh_seconds: u32,
    screens: Vec<Screen>,
    currency: String,
    wallet_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct Device {
    id: String,
    token: String,
    settings: Settings,
    history: Option<History>,
    snapshots: Vec<Snapshot>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Snapshot {
    page: usize,
    revision: String,
    created: u64,
    slide: Slide,
}

#[derive(Clone, Serialize, Deserialize)]
enum Slide {
    Quote(String),
    Price { currency: String, price: f64 },
    Wallet(Box<History>),
}

impl Guest for Gertybox {
    fn list_devices(_: String) -> String {
        reply(list())
    }

    fn save_device(input: String) -> String {
        reply(save(&input))
    }

    fn delete_device(input: String) -> String {
        reply(delete(&input))
    }

    fn device_page(input: String) -> String {
        reply(page(&input, false))
    }

    fn preview(input: String) -> String {
        reply(page(&input, true))
    }

    fn device_image(input: String) -> String {
        match image(&input) {
            Ok(body) => json!({"status":200, "body":body, "download":{
                "filename":"gertybox.png","content_type":"image/png","encoding":"base64"
            }})
            .to_string(),
            Err(err) => reply(Err(err)),
        }
    }

    fn refresh_wallet(input: String) -> String {
        match refresh(&input) {
            Ok(()) => json!({"ok":true}),
            Err(err) => json!({"ok":false,"error":err.1}),
        }
        .to_string()
    }
}
export!(Gertybox);

fn reply(result: Outcome<Value>) -> String {
    let (status, body) = match result {
        Ok(value) => (200, value),
        Err(Error(status, message)) => (status, json!({"detail":message})),
    };
    json!({"status":status,"headers":{"Cache-Control":"private, no-store"},"body":body}).to_string()
}

fn parse<T: serde::de::DeserializeOwned>(input: &str) -> Outcome<T> {
    serde_json::from_str(input).map_err(|_| Error(422, "Invalid request."))
}

fn identifier(prefix: &str) -> String {
    host::random_id(&host::IdRequest {
        prefix: prefix.into(),
    })
    .id
}

fn secret() -> String {
    format!("{}{}", identifier("g"), identifier("b"))
}

fn wallets() -> Vec<host::Wallet> {
    host::list_user_wallets(&host::WalletFilter {
        wallet_type: Some("lightning".into()),
    })
    .wallets
}

fn describe(device: &Device) -> Value {
    let url = format!(
        "{}/api/v1/ext/gertybox/pages/{}/{}",
        device.settings.origin, device.id, device.token
    );
    json!({"id":device.id,"settings":device.settings,"url":url})
}

fn list() -> Outcome<Value> {
    let devices: Vec<_> = store::list()?.iter().map(describe).collect();
    let wallets: Vec<_> = wallets()
        .iter()
        .map(|w| json!({"id":w.id,"name":w.name}))
        .collect();
    Ok(json!({"devices":devices,"wallets":wallets}))
}

fn save(input: &str) -> Outcome<Value> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Request {
        id: Option<String>,
        settings: Settings,
        #[serde(default)]
        rotate: bool,
    }
    let Request {
        id,
        mut settings,
        rotate,
    } = parse(input)?;
    validate(&mut settings)?;
    let previous = id.as_deref().map(store::get).transpose()?;
    if previous.is_none() && store::list()?.len() >= 100 {
        return Err(Error(422, "Maximum of 100 displays reached."));
    }
    let old_wallet = previous
        .as_ref()
        .and_then(|d| d.settings.wallet_id.as_ref());
    let history = if let Some(wallet) = &settings.wallet_id {
        if !wallets().iter().any(|w| w.id == *wallet) {
            return Err(Error(422, "Choose one of your Lightning wallets."));
        }
        Some(history::refresh(wallet, host::now().timestamp)?)
    } else {
        None
    };
    let id = id.unwrap_or_else(|| identifier("box"));
    // A link issued for non-financial content must never silently gain wallet access.
    let token = match previous.as_ref() {
        Some(old) if !rotate && old_wallet == settings.wallet_id.as_ref() => old.token.clone(),
        _ => secret(),
    };
    let device = Device {
        id,
        token,
        settings,
        history,
        snapshots: Vec::new(),
    };
    if device.history.is_some() && old_wallet.is_none() {
        history::schedule(&device.id);
    } else if device.history.is_none() && old_wallet.is_some() {
        history::unschedule(&device.id);
    }
    store::save(&device)?;
    Ok(describe(&device))
}

fn validate(settings: &mut Settings) -> Outcome<()> {
    settings.name = settings.name.trim().to_owned();
    if settings.name.is_empty()
        || settings.name.chars().count() > 64
        || settings.refresh_seconds == 0
    {
        return Err(Error(
            422,
            "Enter a device name and a positive refresh interval.",
        ));
    }
    let authority = settings
        .origin
        .strip_prefix("https://")
        .or_else(|| settings.origin.strip_prefix("http://"))
        .unwrap_or("");
    if authority.is_empty()
        || authority.len() > 255
        || !authority
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-:[]".contains(&c))
    {
        return Err(Error(422, "Expected an HTTP or HTTPS origin."));
    }
    let screens = &settings.screens;
    if screens.is_empty()
        || screens.len() > 3
        || screens
            .iter()
            .enumerate()
            .any(|(i, s)| screens[..i].contains(s))
    {
        return Err(Error(422, "Choose at least one screen without duplicates."));
    }
    if screens.contains(&Screen::Wallet) != settings.wallet_id.is_some() {
        return Err(Error(
            422,
            "Choose a wallet only when displaying its history.",
        ));
    }
    if settings.currency.len() != 3 || !settings.currency.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(Error(422, "Invalid currency code."));
    }
    Ok(())
}

#[derive(Deserialize)]
struct DeviceRequest {
    id: String,
    token: Option<String>,
    page: Option<String>,
    revision: Option<String>,
}

fn delete(input: &str) -> Outcome<Value> {
    let req: DeviceRequest = parse(input)?;
    let device = store::get(&req.id)?;
    if device.settings.wallet_id.is_some() {
        history::unschedule(&device.id);
    }
    store::delete(&device.id);
    Ok(json!({"deleted":true}))
}

fn refresh(input: &str) -> Outcome<()> {
    #[derive(Deserialize)]
    struct Job {
        #[serde(rename = "scheduleId")]
        schedule_id: String,
        data: DeviceRequest,
    }
    let job: Job = parse(input)?;
    if job.schedule_id != format!("gertybox.{}", job.data.id) {
        return Err(Error(403, "Unexpected schedule."));
    }
    let mut device = store::get(&job.data.id)?;
    if let Some(wallet) = &device.settings.wallet_id {
        device.history = Some(history::refresh(wallet, host::now().timestamp)?);
        store::save(&device)?;
    }
    Ok(())
}

fn page(input: &str, preview: bool) -> Outcome<Value> {
    let req: DeviceRequest = parse(input)?;
    let mut d = store::get(&req.id)?;
    if !preview && req.token.as_deref() != Some(&d.token) {
        return Err(Error(404, "Device unavailable."));
    }
    let count = d.settings.screens.len();
    let index = req
        .page
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|i| *i < count)
        .unwrap_or(0);
    let now = host::now().timestamp;
    let snapshot = snapshot(&mut d, index, now)?;
    let profile = d.settings.profile;
    if preview {
        return Ok(json!({"png":render::png(profile,&snapshot.slide,snapshot.created)?}));
    }
    let (width, height) = profile.size();
    let url = format!(
        "{}/api/v1/ext/gertybox/images/{}/{}.png",
        d.settings.origin, d.id, snapshot.revision
    );
    Ok(json!({
        "schema_version":1,"sleep_mode":false,"image_url":url,"image_revision":snapshot.revision,
        "refresh_seconds":d.settings.refresh_seconds,"page":index,"next_page":(index+1)%count,
        "page_count":count,"screen_name":d.settings.screens[index],"device_type":profile,
        "width":width,"height":height,"colour_theme":(!profile.mono()).then_some("Orange Pill")
    }))
}

fn image(input: &str) -> Outcome<String> {
    let req: DeviceRequest = parse(input)?;
    let d = store::get(&req.id)?;
    let now = host::now().timestamp;
    let snapshot = d
        .snapshots
        .iter()
        .find(|s| Some(&s.revision) == req.revision.as_ref() && valid(s, now))
        .ok_or(Error(410, "Image expired. Fetch the page again."))?;
    render::png(d.settings.profile, &snapshot.slide, snapshot.created)
}

fn valid(s: &Snapshot, now: u64) -> bool {
    now.saturating_sub(s.created) < 86_400
        && match &s.slide {
            Slide::Wallet(h) => now.saturating_sub(h.updated) < 900,
            _ => true,
        }
}

fn snapshot(d: &mut Device, index: usize, now: u64) -> Outcome<Snapshot> {
    let refresh = u64::from(d.settings.refresh_seconds);
    if let Some(s) = d
        .snapshots
        .iter()
        .find(|s| s.page == index && valid(s, now) && now.saturating_sub(s.created) < refresh)
    {
        return Ok(s.clone());
    }
    let slide = match d.settings.screens[index] {
        Screen::Quote => Slide::Quote(quote(now / refresh)?),
        Screen::Price => {
            let currency = d.settings.currency.clone();
            let price = utils_currencies::rate(&utils_currencies::Code {
                currency: currency.clone(),
            })
            .price;
            if !price.is_finite() || price <= 0.0 {
                return Err(Error(503, "Exchange rate unavailable."));
            }
            Slide::Price { currency, price }
        }
        Screen::Wallet => {
            let history = d
                .history
                .as_ref()
                .filter(|h| now.saturating_sub(h.updated) < 900)
                .ok_or(Error(503, "Wallet history needs an update."))?;
            Slide::Wallet(Box::new(history.clone()))
        }
    };
    let s = Snapshot {
        page: index,
        revision: secret(),
        created: now,
        slide,
    };
    d.snapshots.retain(|old| old.page != index);
    d.snapshots.push(s.clone());
    store::save(d)?;
    Ok(s)
}

fn quote(slot: u64) -> Outcome<String> {
    #[derive(Deserialize)]
    struct Quote {
        text: String,
    }
    let mut quotes: Vec<Quote> = serde_json::from_str(include_str!("../assets/satoshi.json"))?;
    quotes.retain(|q| {
        q.text.is_ascii() && q.text.len() <= 180 && q.text.split_whitespace().all(|w| w.len() <= 20)
    });
    if quotes.is_empty() {
        return Err(Error(503, "Quotes unavailable."));
    }
    Ok(quotes.swap_remove(slot as usize % quotes.len()).text)
}
