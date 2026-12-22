use axum::{
    body::Bytes,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use image::{
    DynamicImage, GrayImage, ImageReader, Limits, codecs::jpeg::JpegEncoder,
    imageops::FilterType,
};
use ravif::{BitDepth, Encoder, Img};
use reqwest::{Client, redirect};
use rgb::FromSlice;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File, FileTimes, Metadata},
    hash::{BuildHasher, RandomState},
    io::{self, Cursor, Read},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};
use tokio::{
    sync::{
        OnceCell, Semaphore,
        mpsc::{Receiver, Sender, channel},
    },
    task::{JoinSet, spawn_blocking},
    time::{Instant, sleep, timeout, timeout_at},
};

const USER_AGENT: &str = "Shelf (https://shlf.bid)";
const FOUND: &str = "public, max-age=31536000, immutable";
const EDITED: &str = "public, max-age=3600, s-maxage=604800";
const RETRY_AFTER: &str = "2";
const MISSING: &str = "public, max-age=86400, s-maxage=604800";
const DAY: Duration = Duration::from_secs(86_400);
const MISSING_FOR: Duration = DAY.saturating_mul(30);
const UNAVAILABLE_FOR: Duration = Duration::from_secs(900);
const TIMEOUT: Duration = Duration::from_secs(6);
const BETTER_WAIT: Duration = Duration::from_millis(200);
const ANSWER_WAIT: Duration = Duration::from_secs(8);
const SECOND_TRY_WAIT: Duration = Duration::from_secs(1);
const PREPARE_INTERVAL: Duration = Duration::from_secs(1);
const KNOWN_INTERVAL: Duration = Duration::from_millis(1);
const COVERS_AT_ONCE: usize = 128;
const MAX_WAIT: Duration = Duration::from_secs(10);
const MAX_DECODED_BYTES: u64 = 64 << 20;
const MAX_RATIO: u32 = 4;
const MIN_FREE_SHARE: u64 = 10;
const CLEAN_INTERVAL: Duration = Duration::from_secs(3600);
const CLEAN_BELOW_PERCENT: u64 = 17;
const CLEAN_UNTIL_PERCENT: u64 = 20;
const MAX_WAITING_SIZES: usize = 128;
const MAX_REDIRECTS: usize = 5;
const DOWNLOAD_BYTES: std::ops::RangeInclusive<usize> = 1000..=8 << 20;
const HEADER_BYTES: usize = 1800;
const MIN_SIDE: u32 = 60;
const MIN_CONTRAST: f32 = 6.0;
const OTHER_LIBRARIES: u32 = 1_000_000_000;
const OPEN_LIBRARY_AUTHORS: u32 = 1_000_000_000;

pub const DNB: u8 = 1;
pub const DIGAR: u8 = 2;
pub const ISBN: u8 = 3;
pub const BOOKBITES: u8 = 4;
pub const OPEN_LIBRARY: u8 = 5;

static ENCODERS: Semaphore = Semaphore::const_new(2);
static DECODERS: Semaphore = Semaphore::const_new(2);

const PLACEHOLDERS: [&str; 9] = [
    "8bf2a9cd37b94da1ed83f086f43a738f1f019deb65cf985e3e0e3c67c1cccfdf",
    "bb49df40d81c350fec267825e160f2c535df58a90e2196e6576095983e5aa36d",
    "a9af512c1e52ed9cafd06b8f212bf13940976703ee3a38573df558e28ce31a21",
    "e3f8c414b288cbdf4e6d1e00eb6d3826157d10a5b5628b9318f726ea490eca12",
    "9a7d8d19a70d6b6011b74850b98f18228e8a97bfb673e0268fa2ab8ce54f1690",
    "b5ef1d4bff2d0f057b6b8239c03c08bfe44206c7f5ae92fe05864f22ad3eb7b9",
    "f84e75694fef8121d7fed94ab7f1a92751e48188e512d66207498f6825fc9408",
    "5acac714aa0a2e0fe540b28d371d10248a0f3e1ddd466a92233be75f3cc7047f",
    "064f59cc5c082ad3c25499d4428076fa0ebb38810015ecacd6135b99573e96c7",
];

type Found = (usize, String, Result<DynamicImage, Failure>);
type Turns = Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>;
type Waiting = Arc<OnceCell<Result<Bytes, Failure>>>;

pub struct Covers {
    directory: PathBuf,
    client: Client,
    running: Mutex<HashMap<PathBuf, Waiting>>,
    turns: Turns,
    places: Semaphore,
    others: Sender<(PathBuf, DynamicImage)>,
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Book,
    Author,
}

impl Shape {
    fn widths(self) -> &'static [u32] {
        match self {
            Shape::Book => &BOOK_WIDTHS,
            Shape::Author => &[96, 192],
        }
    }

    fn height(self, width: u32) -> u32 {
        if self == Shape::Book { width * 3 / 2 } else { width }
    }

    fn width(self, file: &str) -> Option<u32> {
        let mut widths = self.widths().iter().copied();
        widths.find(|width| file.strip_suffix(".avif") == Some(&width.to_string()))
    }
}

#[derive(Clone, Copy)]
enum Failure {
    Missing,
    Unavailable,
}

impl Covers {
    pub async fn book(
        self: &Arc<Self>,
        sources: Vec<Vec<String>>,
        file: &str,
    ) -> Response {
        let Some(width) = Shape::Book.width(file) else { return missing() };
        self.answer(sources, Shape::Book, width).await
    }

    /// Fetches and encodes a cover nobody asked for yet, at most one per interval.
    pub async fn prepare(self: &Arc<Self>, sources: Vec<Vec<String>>) {
        let Some(first) = sources.iter().flatten().next() else { return };
        let is_stored = self.file(first, "160.avif").exists();
        if is_stored || self.known_failure(first).is_some() {
            return sleep(KNOWN_INTERVAL).await;
        }
        sleep(PREPARE_INTERVAL).await;
        let _ = self.image(sources, Shape::Book, 160).await;
    }

    /// Removes the least recently requested images whenever the disk gets full.
    pub async fn keep_space(self: Arc<Self>) {
        loop {
            let covers = self.clone();
            let cleaning = spawn_blocking(move || {
                let bytes = missing_space(&covers.directory)?;
                remove_least_recently_requested(&covers.directory, bytes)
            });
            if let Ok(Err(error)) = cleaning.await {
                eprintln!("cannot clean up covers: {error}");
            }
            sleep(CLEAN_INTERVAL).await;
        }
    }

    pub async fn author(self: &Arc<Self>, number: u32, file: &str) -> Response {
        let Some(width) = Shape::Author.width(file) else { return missing() };
        if number >= OPEN_LIBRARY_AUTHORS {
            return missing();
        }
        let photo = format!(
            "https://covers.openlibrary.org/a/olid/OL{number}A-L.jpg?default=false"
        );
        self.answer(vec![vec![photo]], Shape::Author, width).await
    }
}

pub async fn edited(directory: &Path, image: &str, file: &str) -> Response {
    let width = file.strip_suffix(".avif").and_then(|width| width.parse::<u32>().ok());
    let Some(width) = width.filter(|_| image != "none") else { return missing() };
    let file = directory.join(format!("images/{image}.{width}.avif"));
    let Ok(image) = tokio::fs::read(file).await else { return missing() };
    let headers = [(header::CONTENT_TYPE, "image/avif"), (header::CACHE_CONTROL, EDITED)];
    (headers, image).into_response()
}

fn later() -> Response {
    let headers =
        [(header::RETRY_AFTER, RETRY_AFTER), (header::CACHE_CONTROL, "no-store")];
    (StatusCode::SERVICE_UNAVAILABLE, headers).into_response()
}

fn missing() -> Response {
    (StatusCode::NOT_FOUND, [(header::CACHE_CONTROL, MISSING)]).into_response()
}

pub fn sources(cover: u32, source: u8, isbns: &[String], work: u32) -> Vec<Vec<String>> {
    let key = isbn13(cover);
    let open_library = "https://covers.openlibrary.org/b";
    let catalogue = match source {
        OPEN_LIBRARY => vec![format!("{open_library}/id/{cover}-L.jpg"), archived(cover)],
        DNB => vec![format!("https://portal.dnb.de/opac/mvb/cover?isbn={key}")],
        DIGAR => vec![format!("https://www.digar.ee/arhiiv/nlib-digar:{cover}?thumb=1")],
        ISBN => {
            let own = format!("{open_library}/isbn/{key}-L.jpg?default=false");
            [vec![own], by_isbn(&key)].concat()
        }
        BOOKBITES => {
            vec![format!("https://bookbites-prod-se.covers.bookbites.com/{key}")]
        }
        _ => Vec::new(),
    };
    let is_listed = work < OTHER_LIBRARIES;
    let record = format!("https://openlibrary.org/works/OL{work}W.json");
    let groups = [
        catalogue,
        isbns.iter().flat_map(|isbn| by_isbn(isbn)).collect(),
        is_listed.then_some(record).into_iter().collect(),
    ];
    groups.into_iter().filter(|group| !group.is_empty()).collect()
}

fn archived(id: u32) -> String {
    let path = if id < 8_000_000 {
        let item = format!("olcovers{}", id / 10_000);
        format!("{item}/{item}-L.zip/{id}-L.jpg")
    } else {
        let item = format!("l_covers_{:04}", id / 1_000_000);
        format!("{item}/{item}_{:02}.zip/{id:010}-L.jpg", id / 10_000 % 100)
    };
    format!("https://archive.org/download/{path}")
}

fn isbn13(key: u32) -> String {
    let body = (978_000_000_000 + u64::from(key)).to_string();
    let digits = body.bytes().map(|byte| u32::from(byte - b'0'));
    let sum: u32 = digits.zip([1, 3].into_iter().cycle()).map(|(a, b)| a * b).sum();
    format!("{body}{}", (10 - sum % 10) % 10)
}

fn isbn10(isbn: &str) -> Option<String> {
    let body = isbn.strip_prefix("978")?.get(..9)?;
    let digits = body.bytes().map(|byte| u32::from(byte - b'0'));
    let sum: u32 = digits.zip((2..=10).rev()).map(|(a, b)| a * b).sum();
    let check = match (11 - sum % 11) % 11 {
        10 => "X".to_string(),
        digit => digit.to_string(),
    };
    Some(format!("{body}{check}"))
}

fn by_isbn(isbn: &str) -> Vec<String> {
    let google = format!(
        "https://books.google.com/books/content?vid=ISBN{isbn}\
         &printsec=frontcover&img=1&zoom=1&fife=w800"
    );
    let amazon = isbn10(isbn).map(|isbn| {
        format!("https://images-na.ssl-images-amazon.com/images/P/{isbn}.01.L.jpg")
    });
    [Some(google), amazon].into_iter().flatten().collect()
}

impl Covers {
    pub fn new(directory: PathBuf) -> Covers {
        let client = Client::builder()
            .connect_timeout(TIMEOUT)
            .timeout(TIMEOUT)
            .user_agent(USER_AGENT)
            .redirect(redirect::Policy::custom(|attempt| {
                let is_too_long = attempt.previous().len() >= MAX_REDIRECTS;
                match is_too_long || attempt.url().scheme() != "https" {
                    true => attempt.stop(),
                    false => attempt.follow(),
                }
            }))
            .build()
            .expect("HTTP client can be built");
        let (others, waiting) = channel(MAX_WAITING_SIZES);
        tokio::spawn(encode_in_background(waiting));
        Covers {
            directory,
            client,
            running: Mutex::default(),
            turns: Mutex::default(),
            places: Semaphore::new(COVERS_AT_ONCE),
            others,
        }
    }

    fn file(&self, source: &str, name: &str) -> PathBuf {
        let key = hex(&Sha256::digest(format!("1\n{source}"))[..12]);
        self.directory.join(&key[..2]).join(format!("{key}.{name}"))
    }

    fn known_failure(&self, source: &str) -> Option<Failure> {
        let failures = [
            (Failure::Missing, "absent", MISSING_FOR),
            (Failure::Unavailable, "unavailable", UNAVAILABLE_FOR),
        ];
        let mut failures = failures.into_iter();
        let found = failures
            .find(|(_, name, lifetime)| is_recent(&self.file(source, name), *lifetime));
        found.map(|(failure, _, _)| failure)
    }

    async fn answer(
        self: &Arc<Self>,
        sources: Vec<Vec<String>>,
        shape: Shape,
        width: u32,
    ) -> Response {
        match timeout(ANSWER_WAIT, self.image(sources, shape, width)).await {
            Ok(Ok(image)) => {
                let headers = [
                    (header::CONTENT_TYPE, "image/avif"),
                    (header::CACHE_CONTROL, FOUND),
                ];
                (headers, image).into_response()
            }
            Ok(Err(Failure::Missing)) => missing(),
            Ok(Err(Failure::Unavailable)) | Err(_) => later(),
        }
    }

    async fn image(
        self: &Arc<Self>,
        sources: Vec<Vec<String>>,
        shape: Shape,
        width: u32,
    ) -> Result<Bytes, Failure> {
        let first = sources.iter().flatten().next().ok_or(Failure::Missing)?;
        let file = self.file(first, &format!("{width}.avif"));
        let stored = file.clone();
        if let Ok(Ok(image)) = spawn_blocking(move || read_requested(&stored)).await {
            return Ok(image.into());
        }
        let waiting = {
            let mut running = self.running.lock().unwrap();
            running.retain(|_, waiting| Arc::strong_count(waiting) > 1);
            running.entry(file).or_default().clone()
        };
        let covers = self.clone();
        let creating = tokio::spawn(async move {
            let create = || covers.create(sources, shape, width);
            waiting.get_or_init(create).await.clone()
        });
        creating.await.unwrap_or(Err(Failure::Unavailable))
    }

    async fn create(
        &self,
        sources: Vec<Vec<String>>,
        shape: Shape,
        width: u32,
    ) -> Result<Bytes, Failure> {
        let first = sources.iter().flatten().next().ok_or(Failure::Missing)?.clone();
        let file = |width: u32| self.file(&first, &format!("{width}.avif"));
        let turn = self.turn(&first);
        let _turn = turn.lock().await;
        if let Some(failure) = self.known_failure(&first) {
            return Err(failure);
        }

        let place = timeout(MAX_WAIT, self.places.acquire()).await;
        let _place = place.map_err(|_| Failure::Unavailable)?;
        if let Ok(image) = tokio::fs::read(file(width)).await {
            return Ok(image.into());
        }
        let others = shape.widths().iter().copied();
        let others = others.filter(|&other| other != width && other != RARE_WIDTH);
        let files = [width].into_iter().chain(others).map(|width| (width, file(width)));
        let image = match self.chosen(&first, sources, shape).await {
            Ok(image) => self.encoded(image, shape, files.collect()).await,
            Err(failure) => Err(failure),
        };
        let name = match image {
            Ok(_) => return image,
            Err(Failure::Missing) => "absent",
            Err(Failure::Unavailable) => "unavailable",
        };
        let marker = self.file(&first, name);
        let _ = spawn_blocking(move || store(&marker, b"")).await;
        image
    }

    /// The sizes of a cover are created one after another, from the same picture.
    fn turn(&self, first: &str) -> Arc<tokio::sync::Mutex<()>> {
        let mut turns = self.turns.lock().unwrap();
        turns.retain(|_, turn| Arc::strong_count(turn) > 1);
        turns.entry(first.to_string()).or_default().clone()
    }

    /// The picture an earlier size was made of, otherwise the best one, which is noted.
    async fn chosen(
        &self,
        first: &str,
        sources: Vec<Vec<String>>,
        shape: Shape,
    ) -> Result<DynamicImage, Failure> {
        let note = self.file(first, "source");
        let noted = tokio::fs::read_to_string(&note).await.ok();
        let known =
            noted.filter(|address| sources.iter().flatten().any(|a| a == address));
        if let Some(address) = known
            && let Ok((_, image)) = self.download(vec![vec![address]], shape).await
        {
            return Ok(image);
        }
        let (address, image) = self.download(sources, shape).await?;
        let _ = spawn_blocking(move || store(&note, address.as_bytes())).await;
        Ok(image)
    }

    async fn download(
        &self,
        sources: Vec<Vec<String>>,
        shape: Shape,
    ) -> Result<(String, DynamicImage), Failure> {
        let pending: Vec<usize> = sources.iter().map(Vec::len).collect();
        let mut running = JoinSet::new();
        for (group, addresses) in sources.into_iter().enumerate() {
            for address in addresses {
                let client = self.client.clone();
                running.spawn(async move {
                    let found = fetch_twice(&client, &address, shape).await;
                    (group, address, found)
                });
            }
        }
        best_of(pending, running).await
    }

    async fn encoded(
        &self,
        image: DynamicImage,
        shape: Shape,
        files: Vec<(u32, PathBuf)>,
    ) -> Result<Bytes, Failure> {
        let permit = ENCODERS.acquire().await;
        let others = self.others.clone();
        let encoded = spawn_blocking(move || {
            let _permit = permit;
            let mut sizes = files
                .into_iter()
                .map(|(width, file)| (file, scaled(&image, shape, width)));
            let (file, wanted) = sizes.next()?;
            let encoded = avif(&wanted)?;
            store(&file, &encoded);
            for (file, other) in sizes {
                if (other.width(), other.height()) == (wanted.width(), wanted.height()) {
                    store(&file, &encoded);
                } else {
                    let _ = others.try_send((file, other));
                }
            }
            Some(encoded)
        });
        encoded.await.ok().flatten().map(Bytes::from).ok_or(Failure::Missing)
    }
}

/// The image of the first group that has one. Once any is found, better ones get
/// `BETTER_WAIT` to arrive.
async fn best_of(
    mut pending: Vec<usize>,
    mut running: JoinSet<Found>,
) -> Result<(String, DynamicImage), Failure> {
    let mut failure = Failure::Missing;
    let mut best: Option<(usize, String, DynamicImage)> = None;
    let mut deadline = None;
    loop {
        let next = match deadline {
            Some(deadline) => {
                timeout_at(deadline, running.join_next()).await.ok().flatten()
            }
            None => running.join_next().await,
        };
        let Some(Ok((group, address, found))) = next else { break };
        pending[group] -= 1;
        match found {
            Ok(image) if best.as_ref().is_none_or(|(known, ..)| group < *known) => {
                best = Some((group, address, image));
            }
            Err(Failure::Unavailable) => failure = Failure::Unavailable,
            _ => {}
        }
        let Some((group, ..)) = &best else { continue };
        if pending[..*group].iter().all(|&count| count == 0) {
            break;
        }
        deadline.get_or_insert_with(|| Instant::now() + BETTER_WAIT);
    }
    best.map(|(_, address, image)| (address, image)).ok_or(failure)
}

async fn encode_in_background(mut waiting: Receiver<(PathBuf, DynamicImage)>) {
    while let Some((file, image)) = waiting.recv().await {
        let permit = ENCODERS.acquire().await;
        let encoding = spawn_blocking(move || {
            let _permit = permit;
            if !file.exists()
                && let Some(encoded) = avif(&image)
            {
                store(&file, &encoded);
            }
        });
        let _ = encoding.await;
    }
}

async fn fetch_twice(
    client: &Client,
    address: &str,
    shape: Shape,
) -> Result<DynamicImage, Failure> {
    let found = fetch(client, address, shape).await;
    if !matches!(found, Err(Failure::Unavailable)) {
        return found;
    }
    sleep(SECOND_TRY_WAIT).await;
    fetch(client, address, shape).await
}

async fn fetch(
    client: &Client,
    address: &str,
    shape: Shape,
) -> Result<DynamicImage, Failure> {
    let unavailable = |_| Failure::Unavailable;
    let response = client.get(address).send().await.map_err(unavailable)?;
    let status = response.status();
    if status.is_server_error() || status == StatusCode::TOO_MANY_REQUESTS {
        return Err(Failure::Unavailable);
    }
    let length = response.content_length().unwrap_or(0) as usize;
    if !status.is_success() || length > *DOWNLOAD_BYTES.end() {
        return Err(Failure::Missing);
    }
    if address.ends_with(".json") {
        let record: serde_json::Value = response.json().await.map_err(unavailable)?;
        let covers = record["covers"].as_array().into_iter().flatten();
        let cover = covers.filter_map(|cover| cover.as_u64()).find(|&cover| cover > 0);
        let cover = cover.ok_or(Failure::Missing)?;
        let address = format!("https://covers.openlibrary.org/b/id/{cover}-L.jpg");
        return Box::pin(fetch(client, &address, shape)).await;
    }
    let bytes = response.bytes().await.map_err(unavailable)?;
    let permit = DECODERS.acquire().await;
    let image = spawn_blocking(move || {
        let _permit = permit;
        let largest = *shape.widths().last()?;
        Some(scaled(&decode(&bytes)?, shape, largest))
    });
    image.await.ok().flatten().ok_or(Failure::Missing)
}

fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let header = &bytes[..bytes.len().min(HEADER_BYTES)];
    let is_placeholder = [bytes, header]
        .iter()
        .any(|part| PLACEHOLDERS.contains(&hex(&Sha256::digest(part)).as_str()));
    if is_placeholder || !DOWNLOAD_BYTES.contains(&bytes.len()) {
        return None;
    }
    let mut limits = Limits::default();
    limits.max_alloc = Some(MAX_DECODED_BYTES);
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    reader.limits(limits);

    let image = without_borders(reader.decode().ok()?);
    let (shorter, longer) =
        (image.width().min(image.height()), image.width().max(image.height()));
    let is_usable = longer <= shorter * MAX_RATIO
        && image.width() >= MIN_SIDE
        && image.height() >= MIN_SIDE
        && contrast(&image.to_luma8()) >= MIN_CONTRAST;
    is_usable.then_some(image)
}

fn without_borders(image: DynamicImage) -> DynamicImage {
    let gray = image.to_luma8();
    let (width, height) = gray.dimensions();
    let blank = |limit: u32, length: u32, pixel: &dyn Fn(u32, u32) -> (u32, u32)| {
        let is_blank = |&depth: &u32| {
            let values = (0..length).map(|at| pixel(depth, at));
            let values = values.map(|(x, y)| gray.get_pixel(x, y)[0]);
            let (low, high) = values.fold((u8::MAX, 0), |(low, high), value| {
                (low.min(value), high.max(value))
            });
            high - low <= 20 && (low >= 225 || high <= 30)
        };
        (0..limit).take_while(is_blank).count() as u32
    };
    let top = blank(height / 8, width, &|depth, at| (at, depth));
    let bottom = blank(height / 8, width, &|depth, at| (at, height - 1 - depth));
    let left = blank(width / 8, height, &|depth, at| (depth, at));
    let right = blank(width / 8, height, &|depth, at| (width - 1 - depth, at));
    image.crop_imm(left, top, width - left - right, height - top - bottom)
}

fn contrast(gray: &GrayImage) -> f32 {
    let count = gray.pixels().len() as f32;
    let values = || gray.pixels().map(|pixel| f32::from(pixel[0]));
    let mean = values().sum::<f32>() / count;
    (values().map(|value| (value - mean).powi(2)).sum::<f32>() / count).sqrt()
}

fn scaled(image: &DynamicImage, shape: Shape, width: u32) -> DynamicImage {
    let scale = f64::max(
        f64::from(width) / f64::from(image.width()),
        f64::from(shape.height(width)) / f64::from(image.height()),
    );
    if scale >= 1.0 {
        return image.clone();
    }
    let side = |side: u32| ((f64::from(side) * scale).round() as u32).max(1);
    image.resize_exact(side(image.width()), side(image.height()), FilterType::Lanczos3)
}

fn avif(image: &DynamicImage) -> Option<Vec<u8>> {
    let image = image.to_rgb8();
    let (width, height) = (image.width() as usize, image.height() as usize);
    let encoder = Encoder::new()
        .with_quality(if width <= 200 { 62.0 } else { 56.0 })
        .with_speed(9)
        .with_bit_depth(BitDepth::Eight)
        .with_num_threads(Some(1));
    let pixels = Img::new(image.as_raw().as_rgb(), width, height);
    Some(encoder.encode_rgb(pixels).ok()?.avif_file)
}

const KEPT_WIDTH: u32 = 1280;
const RARE_WIDTH: u32 = 640;
pub const BOOK_WIDTHS: [u32; 3] = [160, 320, RARE_WIDTH];
pub const PHOTO_WIDTHS: [u32; 3] = [96, 192, 384];

pub async fn cleaned(bytes: Bytes) -> Option<Vec<u8>> {
    let permit = DECODERS.acquire().await;
    let cleaned = spawn_blocking(move || {
        let _permit = permit;
        let image = scaled(&decode(&bytes)?, Shape::Book, KEPT_WIDTH).to_rgb8();
        let mut jpeg = Cursor::new(Vec::new());
        let encoder = JpegEncoder::new_with_quality(&mut jpeg, 88);
        image.write_with_encoder(encoder).ok()?;
        Some(jpeg.into_inner())
    });
    cleaned.await.ok().flatten()
}

pub async fn write_sizes(jpeg: Vec<u8>, is_photo: bool, file: PathBuf) -> io::Result<()> {
    let permit = ENCODERS.acquire().await;
    let written = spawn_blocking(move || {
        let _permit = permit;
        let image = image::load_from_memory(&jpeg).map_err(io::Error::other)?;
        let (shape, widths) = match is_photo {
            true => (Shape::Author, &PHOTO_WIDTHS[..]),
            false => (Shape::Book, Shape::Book.widths()),
        };
        for &width in widths {
            let encoded = avif(&scaled(&image, shape, width));
            let encoded =
                encoded.ok_or_else(|| io::Error::other("image is not encoded"))?;
            store(&file.with_extension(format!("{width}.avif")), &encoded);
        }
        Ok(())
    });
    written.await.map_err(io::Error::other)?
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn store(file: &Path, content: &[u8]) {
    let partial =
        file.with_extension(format!("{:x}.part", RandomState::new().hash_one(0)));
    let directory = file.parent().expect("file in a directory");
    let stored = fs::create_dir_all(directory)
        .and_then(|()| require_free_space(directory))
        .and_then(|()| fs::write(&partial, content))
        .and_then(|()| fs::rename(&partial, file));
    if let Err(error) = stored {
        let _ = fs::remove_file(partial);
        eprintln!("cannot store {}: {error}", file.display());
    }
}

fn require_free_space(directory: &Path) -> io::Result<()> {
    let disk = rustix::fs::statvfs(directory)?;
    if disk.f_bavail < disk.f_blocks / MIN_FREE_SHARE {
        return Err(io::Error::other("the disk is nearly full"));
    }
    Ok(())
}

/// The access time notes the last request, as tn1 mounts its disk with `noatime`.
fn read_requested(file: &Path) -> io::Result<Vec<u8>> {
    let mut file = File::open(file)?;
    let mut image = Vec::new();
    file.read_to_end(&mut image)?;
    let _ = file.set_times(FileTimes::new().set_accessed(SystemTime::now()));
    Ok(image)
}

fn missing_space(directory: &Path) -> io::Result<u64> {
    let disk = rustix::fs::statvfs(directory)?;
    let blocks = |percent| disk.f_blocks * percent / 100;
    if disk.f_bavail >= blocks(CLEAN_BELOW_PERCENT) {
        return Ok(0);
    }
    Ok((blocks(CLEAN_UNTIL_PERCENT) - disk.f_bavail) * disk.f_frsize)
}

fn remove_least_recently_requested(directory: &Path, bytes: u64) -> io::Result<()> {
    if bytes == 0 {
        return Ok(());
    }
    let requested_hour = |metadata: &Metadata| metadata.atime() / 3600;
    let mut sizes: BTreeMap<i64, u64> = BTreeMap::new();
    for (_, metadata) in stored_files(directory) {
        *sizes.entry(requested_hour(&metadata)).or_default() += metadata.blocks() * 512;
    }

    let mut freed = 0;
    let last_removed = sizes.into_iter().find(|(_, size)| {
        freed += size;
        freed >= bytes
    });
    let (last_hour, _) = last_removed
        .ok_or_else(|| io::Error::other("they are not what fills the disk"))?;
    stored_files(directory)
        .filter(|(_, metadata)| requested_hour(metadata) <= last_hour)
        .for_each(|(file, _)| drop(fs::remove_file(file)));
    Ok(())
}

fn stored_files(directory: &Path) -> impl Iterator<Item = (PathBuf, Metadata)> {
    let entries =
        |directory: &Path| fs::read_dir(directory).into_iter().flatten().flatten();
    entries(directory)
        .flat_map(move |folder| entries(&folder.path()))
        .filter_map(|file| Some((file.path(), file.metadata().ok()?)))
}

fn is_recent(file: &Path, lifetime: Duration) -> bool {
    let modified = fs::metadata(file).and_then(|metadata| metadata.modified());
    modified.is_ok_and(|time| time.elapsed().is_ok_and(|age| age < lifetime))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn scratch(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join("shelf-site-tests");
        directory.join(format!(
            "{name}-{}-{}",
            std::process::id(),
            RandomState::new().hash_one(0)
        ))
    }
    use image::{ImageFormat, Rgb, RgbImage};

    fn png(image: &RgbImage) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    fn gradient(width: u32, height: u32) -> RgbImage {
        RgbImage::from_fn(width, height, |x, y| {
            Rgb([(x * 7 % 256) as u8, (y * 5 % 256) as u8, (x * y % 256) as u8])
        })
    }

    #[test]
    fn useless_images_are_rejected_and_borders_cut_off() {
        let flat = RgbImage::from_pixel(200, 300, Rgb([120, 130, 140]));
        assert!(decode(&png(&flat)).is_none());
        assert!(decode(&png(&gradient(50, 50))).is_none());
        assert!(decode(b"<html>not an image</html>").is_none());

        let huge = png(&RgbImage::new(5000, 5000));
        assert!(huge.len() > *DOWNLOAD_BYTES.start() && decode(&huge).is_none());
        assert!(decode(&png(&gradient(100, 500))).is_none());

        let mut scan = RgbImage::from_pixel(200, 300, Rgb([255, 255, 255]));
        for (x, y, pixel) in gradient(160, 260).enumerate_pixels() {
            scan.put_pixel(x + 20, y + 20, *pixel);
        }
        let cut = decode(&png(&scan)).unwrap();
        assert_eq!((cut.width(), cut.height()), (160, 260));
    }

    #[tokio::test]
    async fn uploads_are_encoded_anew_in_three_sizes() {
        let upload = Bytes::from(png(&gradient(1500, 2250)));
        let jpeg = cleaned(upload).await.unwrap();
        let kept = image::load_from_memory(&jpeg).unwrap();
        assert_eq!((kept.width(), kept.height()), (1280, 1920));
        let script = Bytes::from_static(b"GIF89a<script>alert(1)</script>");
        assert!(cleaned(script).await.is_none());

        let directory = scratch("uploads");
        write_sizes(jpeg.clone(), false, directory.join("name")).await.unwrap();
        write_sizes(jpeg, true, directory.join("photo")).await.unwrap();
        let mut files: Vec<String> = fs::read_dir(&directory)
            .unwrap()
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        fs::remove_dir_all(directory).unwrap();
        files.sort();
        let book = ["name.160.avif", "name.320.avif", "name.640.avif"];
        let photo = ["photo.192.avif", "photo.384.avif", "photo.96.avif"];
        assert_eq!(files, [book, photo].concat());
    }

    #[test]
    fn images_fill_their_place_without_growing() {
        let size = |width, height, shape, wanted| {
            let image = DynamicImage::ImageRgb8(gradient(width, height));
            let scaled = scaled(&image, shape, wanted);
            (scaled.width(), scaled.height())
        };
        assert_eq!(size(1200, 600, Shape::Book, 320), (960, 480));
        assert_eq!(size(400, 1200, Shape::Book, 160), (160, 480));
        assert_eq!(size(80, 120, Shape::Book, 320), (80, 120));
        assert_eq!(size(300, 400, Shape::Author, 96), (96, 128));
    }

    #[test]
    fn sources_have_the_addresses_of_the_app() {
        assert_eq!(
            archived(6_498_519),
            "https://archive.org/download/olcovers649/olcovers649-L.zip/6498519-L.jpg"
        );
        assert!(
            archived(12_345_678).ends_with("_0012/l_covers_0012_34.zip/0012345678-L.jpg")
        );
        let found = by_isbn("9780747532699");
        assert!(found[0].contains("vid=ISBN9780747532699&"));
        assert!(found[1].ends_with("/0747532699.01.L.jpg"));
    }

    #[tokio::test]
    async fn images_are_encoded_once_and_failures_remembered() {
        let directory = scratch("covers");
        let covers = Arc::new(Covers::new(directory.clone()));
        let source = "https://unreachable.invalid/cover.jpg";
        let wanted = || vec![vec![source.to_string()]];
        let failed = covers.image(wanted(), Shape::Book, 160).await;
        assert!(matches!(failed, Err(Failure::Unavailable)));
        assert!(covers.file(source, "unavailable").exists());

        let image = DynamicImage::ImageRgb8(gradient(200, 300));
        let files =
            [160, 96].map(|width| (width, covers.file(source, &format!("{width}.avif"))));
        let encoded = covers.encoded(image, Shape::Book, files.to_vec());
        let encoded = encoded.await.ok().unwrap();
        assert_eq!(&encoded[4..12], b"ftypavif");
        let kept = covers.image(wanted(), Shape::Book, 160).await;
        assert_eq!(kept.ok().unwrap(), encoded);
        for _ in 0..100 {
            if files[1].1.exists() {
                break;
            }
            sleep(Duration::from_millis(100)).await;
        }
        assert_ne!(fs::read(&files[1].1).unwrap(), encoded);
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn slow_sources_are_not_awaited_once_an_image_is_found() {
        let image = |side| DynamicImage::ImageRgb8(gradient(side, side));
        let race = |better: u64| {
            let mut running: JoinSet<Found> = JoinSet::new();
            for (group, delay, side) in [(0, better, 100), (1, 0, 200)] {
                let image = image(side);
                running.spawn(async move {
                    sleep(Duration::from_millis(delay)).await;
                    (group, String::new(), Ok(image))
                });
            }
            best_of(vec![1, 1], running)
        };
        let width = |found: Result<(String, DynamicImage), Failure>| {
            found.ok().unwrap().1.width()
        };
        assert_eq!(width(race(20).await), 100, "a better one soon after is taken");
        let started = Instant::now();
        assert_eq!(width(race(20_000).await), 200);
        assert!(started.elapsed() < Duration::from_secs(10));
    }

    #[tokio::test]
    async fn every_size_is_made_of_the_picture_of_the_first() {
        use axum::{Router, routing::get};
        use std::sync::atomic::{AtomicBool, Ordering};
        let was_asked = Arc::new(AtomicBool::new(false));
        let slow_at_first = move || async move {
            if !was_asked.swap(true, Ordering::Relaxed) {
                sleep(Duration::from_secs(5)).await;
            }
            png(&gradient(200, 300))
        };
        let other = || async { png(&gradient(150, 300)) };
        let site = Router::new()
            .route("/better", get(slow_at_first))
            .route("/other", get(other));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, site).await });

        let directory = scratch("one-picture");
        let covers = Covers::new(directory.clone());
        let [better, other] = ["better", "other"].map(|name| format!("{address}/{name}"));
        let sources = || vec![vec![better.clone()], vec![other.clone()]];
        for _ in 0..2 {
            assert!(covers.chosen(&better, sources(), Shape::Book).await.is_ok());
            let note = fs::read_to_string(covers.file(&better, "source")).unwrap();
            assert_eq!(note, other);
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn a_source_that_fails_once_is_asked_again() {
        use axum::{Router, routing::get};
        use std::sync::atomic::{AtomicBool, Ordering};
        let was_asked = Arc::new(AtomicBool::new(false));
        let fails_at_first = move || async move {
            match was_asked.swap(true, Ordering::Relaxed) {
                true => Ok(png(&gradient(200, 300))),
                false => Err(StatusCode::SERVICE_UNAVAILABLE),
            }
        };
        let site = Router::new().route("/cover", get(fails_at_first));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}/cover", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, site).await });

        let found = fetch_twice(&Client::new(), &address, Shape::Book).await;
        assert!(found.is_ok());
    }

    #[tokio::test]
    async fn slow_covers_are_answered_later_and_still_finished() {
        let directory = scratch("slow-covers");
        let covers = Arc::new(Covers::new(directory.clone()));
        let source = "https://unreachable.invalid/slow.jpg";
        let wanted = || vec![vec![source.to_string()]];
        let places = covers.places.acquire_many(COVERS_AT_ONCE as u32).await.unwrap();
        let answer = covers.book(wanted(), "160.avif").await;
        assert_eq!(answer.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(answer.headers()[header::RETRY_AFTER], RETRY_AFTER);
        assert_eq!(answer.headers()[header::CACHE_CONTROL], "no-store");

        store(&covers.file(source, "160.avif"), b"cover");
        drop(places);
        let answer = covers.book(wanted(), "160.avif").await;
        assert_eq!(answer.status(), StatusCode::OK);
        fs::remove_dir_all(directory).unwrap();
    }

    #[tokio::test]
    async fn requests_for_the_same_image_share_one_result() {
        let directory = scratch("shared-covers");
        let covers = Arc::new(Covers::new(directory.clone()));
        let sources = || vec![vec!["https://unreachable.invalid/shared.jpg".to_string()]];
        let file = covers.file(&sources()[0][0], "160.avif");
        let running = Waiting::default();
        covers.running.lock().unwrap().insert(file, running.clone());

        let first = running.get_or_init(async || {
            sleep(Duration::from_millis(50)).await;
            Ok(Bytes::from_static(b"shared"))
        });
        let second = covers.image(sources(), Shape::Book, 160);
        let (_, second) = tokio::join!(first, second);
        assert_eq!(second.ok().unwrap(), "shared");

        drop(running);
        let later = covers.image(sources(), Shape::Book, 160).await;
        assert!(matches!(later, Err(Failure::Unavailable)));
        let _ = fs::remove_dir_all(directory);
    }

    #[tokio::test]
    async fn least_recently_requested_images_are_removed_first() {
        let directory = scratch("cleaned-covers");
        let covers = Arc::new(Covers::new(directory.clone()));
        let source = |day: u64| format!("https://unreachable.invalid/{day}.jpg");
        let files = [4, 3, 2, 1].map(|day| covers.file(&source(day), "160.avif"));
        for (file, day) in files.iter().zip([4, 3, 2, 1]) {
            store(file, &[7; 8192]);
            let accessed = FileTimes::new().set_accessed(SystemTime::now() - DAY * day);
            File::open(file).unwrap().set_times(accessed).unwrap();
        }
        let kept = || files.each_ref().map(|file| file.exists());

        let oldest = vec![vec![source(4)]];
        assert!(covers.image(oldest, Shape::Book, 160).await.is_ok());
        remove_least_recently_requested(&directory, 0).unwrap();
        assert_eq!(kept(), [true; 4]);
        remove_least_recently_requested(&directory, 10_000).unwrap();
        assert_eq!(kept(), [true, false, false, true]);
        assert!(remove_least_recently_requested(&directory, 1 << 30).is_err());
        assert_eq!(kept(), [true, false, false, true]);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn failed_writes_leave_no_partial_file() {
        let directory = scratch("failed-covers");
        let file = directory.join("cover.160.avif");
        fs::create_dir_all(file.join("in the way")).unwrap();
        store(&file, b"cover");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn simultaneous_writers_never_expose_a_partial_file() {
        let directory = scratch("stored-covers");
        let file = directory.join("cover.160.avif");
        let content = vec![7; 100_000];
        store(&file, &content);
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| (0..200).for_each(|_| store(&file, &content)));
            }
            for _ in 0..2000 {
                assert!(fs::read(&file).unwrap() == content);
            }
        });
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        fs::remove_dir_all(directory).unwrap();
    }
}
