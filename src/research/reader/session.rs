use super::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Session {
    pub page: usize,
    pub zoom: f64,
    pub width: f32,
    pub marks: Vec<Mark>,
}
#[derive(Serialize, Deserialize)]
pub(super) struct Mark {
    pub location: [usize; 4],
    pub kind: i32,
    pub note: String,
    pub excerpt: String,
}
impl Session {
    pub fn load(path: &Path) -> (Self, Option<PathBuf>, Option<String>) {
        let Some(meta) = fs::metadata(path).ok() else {
            return (Default::default(), None, None);
        };
        let mut hash = Sha256::new();
        hash.update(path.as_os_str().as_encoded_bytes());
        hash.update(format!(
            "{}:{:?}:{}",
            meta.len(),
            meta.modified().ok(),
            cfg!(all(target_os = "macos", not(feature = "portable-pdf")))
        ));
        let name = format!("{:x}.json", hash.finalize());
        let file = if cfg!(feature = "layout-test") {
            path.parent().map(|p| p.join(".inkstone-test").join(name))
        } else {
            platform::data_path("papers").map(|p| p.join(name))
        };
        let Some(p) = file.as_ref() else {
            return (Default::default(), None, None);
        };
        match fs::read_to_string(p) {
            Ok(raw) => match serde_json::from_str(&raw) {
                Ok(state) => (state, file, Some(raw)),
                Err(_) => (Default::default(), None, None),
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (Default::default(), file, None),
            _ => (Default::default(), None, None),
        }
    }
}
impl Reader {
    pub(crate) fn ratio(&self) -> f32 {
        self.session.borrow().width
    }
    pub(super) fn remember(&self) -> bool {
        let Some(file) = &self.storage else {
            return false;
        };
        let mut state = self.session.borrow_mut();
        #[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
        unsafe {
            state.page = ink_pdf_page(self.view);
            state.zoom = ink_pdf_scale(self.view, 0.);
        }
        #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
        {
            state.page = self.view.page.borrow().number;
            state.zoom = self.view.zoom.get() as f64;
        }
        let Ok(raw) = serde_json::to_string(&*state) else {
            return false;
        };
        let mut last = self.last.borrow_mut();
        if last.as_ref() == Some(&raw) {
            return true;
        }
        if fs::create_dir_all(file.parent().unwrap()).is_err() {
            return false;
        }
        if last.is_none() && file.try_exists().unwrap_or(true) {
            return false;
        }
        if document::save_checked(file, &raw, last.as_deref()).is_err() {
            return false;
        }
        *last = Some(raw);
        true
    }
    pub(super) fn location(&self) -> Option<[usize; 4]> {
        #[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
        {
            let mut r = [0; 4];
            (unsafe { ink_pdf_range(self.view, r.as_mut_ptr(), 0) } != 0).then_some(r)
        }
        #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
        {
            let page = self.view.page.borrow().number;
            let (a, b) = self.view.selection.get()?;
            Some([page, a, page, b])
        }
    }
    pub(super) fn select_mark(&self, mut range: [usize; 4], jump: bool) -> bool {
        #[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
        {
            unsafe { ink_pdf_range(self.view, range.as_mut_ptr(), if jump { 2 } else { 1 }) != 0 }
        }
        #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
        {
            let _ = &mut range;
            if !self.action(20, &range[0].to_string()) || self.view.page.borrow().number != range[0]
            {
                return false;
            }
            self.view.selection.set(Some((range[1], range[3])));
            self.view.reveal.set(jump);
            !self.selection().1.is_empty()
        }
    }
    pub(super) fn restore(&self, page: usize) -> bool {
        let state = self.session.borrow();
        let mut ok = true;
        for m in &state.marks {
            if !matches!(m.kind, 4..=6 | 15 | 16)
                || !self.select_mark(m.location, false)
                || !self.action(m.kind, &m.note)
            {
                ok = false;
            }
        }
        if state.zoom.is_finite() && state.zoom > 0. {
            #[cfg(all(target_os = "macos", not(feature = "portable-pdf")))]
            unsafe {
                ink_pdf_scale(self.view, state.zoom.clamp(0.1, 10.));
            }
            #[cfg(not(all(target_os = "macos", not(feature = "portable-pdf"))))]
            self.view.zoom.set(state.zoom.clamp(0.5, 4.) as f32);
        }
        self.action(20, &page.to_string());
        ok
    }
}
