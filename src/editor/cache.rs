// Per editor, excluding document data, GPU copies and in-flight jobs.
// Reserve space for styled text even in image-heavy research notes.
const MIB: usize = 1024 * 1024;
const TOTAL: usize = 192 * MIB;
pub(crate) const LAYOUT: usize = 8 * MIB;
pub(crate) const IMAGES: usize = (TOTAL - LAYOUT) / 2;
pub(crate) const FORMULAS: usize = TOTAL - LAYOUT - IMAGES;
