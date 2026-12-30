/// Heap memory shared with native libraries: fixed size, never reallocated
#[derive(Debug)]
pub struct BufferHandle {
    data: Option<Vec<u8>>,
}

impl BufferHandle {
    pub fn alloc(size: usize) -> Self {
        Self {
            data: Some(vec![0u8; size]),
        }
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Self {
        Self { data: Some(bytes) }
    }

    pub fn is_freed(&self) -> bool {
        self.data.is_none()
    }

    pub fn free(&mut self) {
        self.data = None;
    }

    pub fn size(&self) -> Result<usize, String> {
        self.data
            .as_ref()
            .map(Vec::len)
            .ok_or_else(|| "buffer is freed".to_string())
    }

    pub fn ptr(&self) -> Result<usize, String> {
        self.data
            .as_ref()
            .map(|data| data.as_ptr() as usize)
            .ok_or_else(|| "buffer is freed".to_string())
    }

    pub fn bytes(&self) -> Result<&[u8], String> {
        self.data
            .as_deref()
            .ok_or_else(|| "buffer is freed".to_string())
    }

    pub fn bytes_mut(&mut self) -> Result<&mut [u8], String> {
        self.data
            .as_deref_mut()
            .ok_or_else(|| "buffer is freed".to_string())
    }
}
