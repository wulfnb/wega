//! A Bloom filter of an element's ancestors, which rejects most descendant selectors without
//! walking the tree.
//!
//! Reference (concepts, not code): Stylo `bloom.rs` and `selectors/bloom.rs`. Stylo keeps one
//! counting filter and updates it during traversal; here each parent has a small filter of its
//! own, which its children share.
use std::hash::{DefaultHasher, Hash, Hasher};
use wega_css_selectors::{Combinator, ComplexSelector, SimpleSelector};

const WORDS: usize = 16;
/// Ancestor parts checked per selector. The nearest ones are kept.
const MAX_PARTS: usize = 4;

/// The ids, classes and type names of an element and its ancestors. It can claim a part that
/// is not there, but never misses one that is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct AncestorFilter([u64; WORDS]);

#[derive(Debug, Clone, Copy)]
pub(crate) enum Part<'a> {
    Id(&'a str),
    Class(&'a str),
    /// Type names match ASCII case-insensitively on HTML elements.
    Tag(&'a str),
}

pub(crate) fn hash(part: Part<'_>) -> u32 {
    let mut hasher = DefaultHasher::new();
    match part {
        Part::Id(id) => (0u8, id).hash(&mut hasher),
        Part::Class(class) => (1u8, class).hash(&mut hasher),
        Part::Tag(tag) => {
            2u8.hash(&mut hasher);
            for byte in tag.bytes() {
                byte.to_ascii_lowercase().hash(&mut hasher);
            }
        }
    }
    hasher.finish() as u32
}

/// The two bits of a hash, as `(word, mask)`.
fn bits(hash: u32) -> [(usize, u64); 2] {
    [hash, hash >> 16].map(|h| ((h >> 6) as usize % WORDS, 1u64 << (h & 63)))
}

impl AncestorFilter {
    /// The filter for the children of an element whose own filter is `self`.
    pub fn with_element<'a>(
        mut self,
        id: Option<&str>,
        classes: impl Iterator<Item = &'a str>,
        local_name: &str,
    ) -> Self {
        self.insert(hash(Part::Tag(local_name)));
        if let Some(id) = id {
            self.insert(hash(Part::Id(id)));
        }
        for class in classes {
            self.insert(hash(Part::Class(class)));
        }
        self
    }

    fn insert(&mut self, hash: u32) {
        for (word, mask) in bits(hash) {
            self.0[word] |= mask;
        }
    }

    fn may_contain(&self, hash: u32) -> bool {
        bits(hash)
            .into_iter()
            .all(|(word, mask)| self.0[word] & mask != 0)
    }

    pub(crate) fn may_match(&self, required: &[u32]) -> bool {
        required.iter().all(|hash| self.may_contain(*hash))
    }
}

/// Hashes of parts that some ancestor of a matching element must have.
pub(crate) fn required_ancestors(selector: &ComplexSelector) -> Vec<u32> {
    let mut hashes = Vec::new();
    let Some((_, before)) = selector.items.split_last() else {
        return hashes;
    };
    // Each compound is stored with the combinator that follows it.
    for (compound, combinator) in before.iter().rev() {
        // A sibling is no ancestor, but what contains it also contains the subject.
        if !matches!(
            combinator,
            None | Some(Combinator::Descendant | Combinator::Child)
        ) {
            continue;
        }
        for component in &compound.components {
            let part = match component {
                SimpleSelector::Id(id) => Part::Id(id),
                SimpleSelector::Class(class) => Part::Class(class),
                SimpleSelector::Type(tag) => Part::Tag(tag),
                _ => continue,
            };
            hashes.push(hash(part));
            if hashes.len() == MAX_PARTS {
                return hashes;
            }
        }
    }
    hashes
}
