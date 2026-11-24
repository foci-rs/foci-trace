//! A named synthetic capture.

/// One synthetic capture: the file stem under `synthetic/` and the capture bytes.
pub struct Scenario {
    /// File stem of the `.cap` file.
    pub name: &'static str,
    /// The capture file contents.
    pub bytes: Vec<u8>,
}

impl Scenario {
    /// Names `bytes` as the scenario `name`.
    pub fn new(name: &'static str, bytes: Vec<u8>) -> Self {
        Self { name, bytes }
    }
}
