#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Work,
    Author,
    Series,
    Edition,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edit {
    pub field: String,
    pub value: String,
    pub detail: String,
    pub language: String,
    pub removed: bool,
}

pub trait Overlay: Send + Sync {
    fn edits(&self, kind: Kind, id: u32) -> &[Edit];

    fn merged_into(&self, _kind: Kind, _id: u32) -> Option<u32> {
        None
    }

    fn version(&self) -> u64 {
        0
    }
}

pub struct NoEdits;

impl Overlay for NoEdits {
    fn edits(&self, _kind: Kind, _id: u32) -> &[Edit] {
        &[]
    }
}
