//! Keep Boa on one thread while exposing a Send handle to the native kit server.
use crate::{RenderOptions, Rendered, Resources, Session};

#[cfg(target_arch = "wasm32")]
pub struct SessionHandle(std::cell::RefCell<Session>);

#[cfg(not(target_arch = "wasm32"))]
type Work = Box<dyn FnOnce(&mut Session) + Send>;
#[cfg(not(target_arch = "wasm32"))]
pub struct SessionHandle(std::sync::mpsc::Sender<Work>);

impl SessionHandle {
    pub fn new(html: String, resources: Resources, options: RenderOptions) -> Result<Self, String> {
        Self::open(move || Session::new(&html, resources, &options))
    }

    /// A replay starts at page time zero, which is also the time of its first animation frame: what
    /// the page draws in the callback it requested at load is there from the start. Its caller
    /// chooses each subsequent frame time.
    pub fn at_load(html: String, resources: Resources, options: RenderOptions) -> Result<Self, String> {
        Self::open(move || Session::start(&html, resources, &options, 0))
    }

    fn open(start: impl FnOnce() -> Result<Session, String> + Send + 'static) -> Result<Self, String> {
        #[cfg(target_arch = "wasm32")]
        {
            Ok(Self(std::cell::RefCell::new(start()?)))
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (send, receive) = std::sync::mpsc::channel::<Work>();
            let (ready, result) = std::sync::mpsc::sync_channel(1);
            std::thread::Builder::new()
                .name("html-script".into())
                .stack_size(8 * 1024 * 1024)
                .spawn(move || match start() {
                    Ok(mut session) => {
                        if ready.send(Ok(())).is_err() {
                            return;
                        }
                        for work in receive {
                            work(&mut session);
                        }
                    }
                    Err(error) => {
                        let _ = ready.send(Err(error));
                    }
                })
                .map_err(|error| error.to_string())?;
            result.recv().map_err(|_| "script thread stopped during startup")??;
            Ok(Self(send))
        }
    }

    fn call<T: Send + 'static>(&self, call: impl FnOnce(&mut Session) -> Result<T, String> + Send + 'static) -> Result<T, String> {
        #[cfg(target_arch = "wasm32")]
        {
            call(&mut self.0.borrow_mut())
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            let (send, receive) = std::sync::mpsc::sync_channel(1);
            self.0
                .send(Box::new(move |session| {
                    let _ = send.send(call(session));
                }))
                .map_err(|_| "script thread is unavailable")?;
            receive.recv().map_err(|_| "script thread stopped")?
        }
    }

    pub fn add_fonts(&self) -> Result<bool, String> {
        self.call(|session| Ok(session.add_fonts()))
    }
    pub fn page_text(&self) -> Result<Vec<crate::lent::PageText>, String> {
        self.call(Session::page_text)
    }
    pub fn recordings(&self) -> Result<Vec<crate::Recording>, String> {
        self.call(|session| session.recordings())
    }

    pub fn frame(&self, scale: f64) -> Result<Rendered, String> {
        self.call(move |session| session.frame(scale))
    }
    pub fn area_frame(&self, area: [u32; 4], scale: f64) -> Result<Rendered, String> {
        self.call(move |session| session.area_frame(area, scale))
    }
    pub fn element_frame(&self, selector: &str, scale: f64) -> Result<Rendered, String> {
        let selector = selector.to_owned();
        self.call(move |session| session.element_frame(&selector, scale))
    }
    pub fn page_frame(&self, scale: f64) -> Result<Rendered, String> {
        self.call(move |session| session.page_frame(scale))
    }
    pub fn page_size(&self) -> Result<(u32, u32), String> {
        self.call(|session| session.page_size())
    }
    pub fn elements_naming_files(&self) -> Result<std::collections::BTreeMap<String, String>, String> {
        self.call(|session| session.elements_naming_files())
    }
    /// The files the page asked for so far and was not given ([`Session::missing_files`]).
    pub fn missing_files(&self) -> Result<Vec<String>, String> {
        self.call(|session| session.missing_files())
    }
    pub fn advance(&self, millis: u64) -> Result<bool, String> {
        self.call(move |session| session.advance(millis))
    }
    /// The first script failure, or the earliest timer still due when a bounded step stopped.
    /// The preview can run it in the next step. A movie needs its result for this picture.
    pub fn first_script_failure(&self) -> Result<Option<(std::time::Duration, String)>, String> {
        self.call(|session| {
            let doc = &session.document;
            Ok(doc.first_script_failure().or_else(|| {
                let deadline = doc.next_timer_deadline()?;
                let late = doc.clock_now().checked_duration_since(deadline)?;
                Some((doc.page_time().saturating_sub(late), "timer limit: a callback is still due".to_owned()))
            }))
        })
    }
    pub fn click(&self, x: f32, y: f32) -> Result<bool, String> {
        self.call(move |session| session.click(x, y))
    }
    pub fn element_at(&self, x: f32, y: f32) -> Result<Option<crate::ElementAt>, String> {
        self.call(move |session| session.element_at(x, y))
    }
}
