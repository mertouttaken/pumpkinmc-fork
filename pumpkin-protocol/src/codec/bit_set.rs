use std::io::Read;
use std::io::Write;
use std::num::NonZeroUsize;

use serde::{Serialize, Serializer};

use crate::ser::NetworkReadExt;
use crate::ser::NetworkWriteExt;
use crate::ser::ReadingError;
use crate::ser::WritingError;

use super::Codec;

pub struct BitSet(pub Box<[i64]>);

impl Codec<BitSet> for BitSet {
    /// The maximum size of the `BitSet` is `remaining / 8`.
    const MAX_SIZE: NonZeroUsize = unsafe { NonZeroUsize::new_unchecked(usize::MAX) };

    fn written_size(&self) -> usize {
        crate::VarInt::from(self.0.len()).written_size() + self.0.len() * 8
    }

    fn encode(&self, write: &mut impl Write) -> Result<(), WritingError> {
        write.write_var_int(&self.0.len().into())?;
        for b in &self.0 {
            write.write_i64_be(*b)?;
        }

        Ok(())
    }

    fn decode(read: &mut impl Read) -> Result<Self, ReadingError> {
        // Read length
        let length = read.get_var_int()?;
        if length.0 < 0 {
            return Err(ReadingError::Message("Negative bitset length".into()));
        }
        let mut array = Vec::new();
        for _ in 0..length.0 {
            let long = read.get_i64_be()?;
            array.push(long);
        }
        Ok(BitSet(array.into_boxed_slice()))
    }
}

impl Serialize for BitSet {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        (crate::VarInt::from(self.0.len()), self.0.as_ref()).serialize(serializer)
    }
}
