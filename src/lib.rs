#![doc = include_str!("../README.md")]

use std::fmt::Debug;


pub struct MdbFile<'a>(&'a [u8]);

#[derive(Debug, PartialEq)]
pub enum Error {
	KeyExist, // Key/data pair already exists",
	NotFound, // No matching key/data pair found",
	PageNotfound, // Requested page not found",
	Corrupted, // Located page was wrong type",
	Panic, // Update of meta page failed or environment had fatal error",
	VersionMismatch, // Database environment version mismatch",
	Invalid, // File is not an LMDB file",
	MapFull, // Environment mapsize limit reached",
	DbsFull, // Environment maxdbs limit reached",
	ReadersFull, // Environment maxreaders limit reached",
	TlsFull, // Thread-local storage keys full - too many environments open",
	TxnFull, // Transaction has too many dirty pages - transaction too big",
	CursorFull, // Internal error - cursor stack limit reached",
	PageFull, // Internal error - page has no more space",
	MapResized, // Database contents grew beyond environment mapsize",
	Incompatible, // Operation and DB incompatible, or DB flags changed",
	BadRslot, // Invalid reuse of reader locktable slot",
	BadTxn, // Transaction must abort, has a child, or is invalid",
	BadValsize, // Unsupported size of key/DB name/data, or wrong DUPFIXED size",
	BadDbi, // The specified DBI handle was closed/changed unexpectedly",
	Problem, // Unexpected problem - txn should abort",
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use Error::*;
        f.write_str(match self {
            KeyExist => "Key/data pair already exists",
            NotFound => "No matching key/data pair found",
            PageNotfound => "Requested page not found",
            Corrupted => "Located page was wrong type",
            Panic => "Update of meta page failed or environment had fatal error",
            VersionMismatch => "Database environment version mismatch",
            Invalid => "File is not an LMDB file",
            MapFull => "Environment mapsize limit reached",
            DbsFull => "Environment maxdbs limit reached",
            ReadersFull => "Environment maxreaders limit reached",
            TlsFull => "Thread-local storage keys full - too many environments open",
            TxnFull => "Transaction has too many dirty pages - transaction too big",
            CursorFull => "Internal error - cursor stack limit reached",
            PageFull => "Internal error - page has no more space",
            MapResized => "Database contents grew beyond environment mapsize",
            Incompatible => "Operation and DB incompatible, or DB flags changed",
            BadRslot => "Invalid reuse of reader locktable slot",
            BadTxn => "Transaction must abort, has a child, or is invalid",
            BadValsize => "Unsupported size of key/DB name/data, or wrong DUPFIXED size",
            BadDbi => "The specified DBI handle was closed/changed unexpectedly",
            Problem => "Unexpected problem - txn should abort",
        })
    }
}

impl std::error::Error for Error {}

const PAGE_SIZE : usize = 0x1000;

const PAGE_HEADER_SIZE : usize = 0x10; // PAGEHDRSZ in cryptic.
const PAGE_BASE : usize = 0;

/// pgno_t in mdb.c. To keep things consistent, I'm assuming usize=u64
type PageNumber = u64;

// type IndexType = u16;

pub const EMPTY_ROOT : PageNumber = !0;

mod page_flags {
    pub const BRANCH : u16 = 0x01;		// branch page
    pub const LEAF : u16 = 0x02;		// leaf page
    pub const OVERFLOW : u16 = 0x04;	// overflow page
    pub const META : u16 = 0x08;		// meta page
    pub const DIRTY : u16 = 0x10;		// dirty page, also set for #P_SUBP pages
    pub const LEAF2 : u16 = 0x20;		// for #MDB_DUPFIXED records
    pub const SUBP : u16 = 0x40;		// for #MDB_DUPSORT sub-pages
    pub const LOOSE : u16 = 0x4000;		// page was dirtied then freed, can be reused
    pub const KEEP : u16 = 0x8000;		// leave this page alone during spill
}

pub struct Page<'a>(&'a [u8]);

impl<'a> Page<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Self {
        assert!(bytes.len() == PAGE_SIZE);
        Self(bytes)
    }

    /// The page number of this page
    pub fn page_number(&self) -> u64 { u64::from_le_bytes(self.0[0..8].try_into().unwrap()) }

    /// Random data used by some page variants.
    pub fn pad(&self) -> u16 { u16::from_le_bytes(self.0[8..10].try_into().unwrap()) }

    /// 16 bit flags word. See is_leaf() etc.
    pub fn flags(&self) -> u16 { u16::from_le_bytes(self.0[10..12].try_into().unwrap()) }

    /// End of key offset table in bytes
    pub fn lower(&self) -> usize { u16::from_le_bytes(self.0[12..14].try_into().unwrap()) as usize }

    /// Start of key/value pairs in bytes
    pub fn upper(&self) -> usize { u16::from_le_bytes(self.0[14..16].try_into().unwrap()) as usize }

    /// Alias for lower/upper used by some page variants.
    pub fn overflow_pages(&self) -> u32 { u32::from_le_bytes(self.0[12..16].try_into().unwrap()) }

    /// How many key/value pairs or key/branch pairs.
    pub fn num_keys(&self) -> usize { (self.lower() as usize - (PAGE_HEADER_SIZE-PAGE_BASE)) / 2 }

    /// How many bytes are left in this page?
    pub fn size_left(&self) -> usize { (self.upper() - self.lower()) as usize }

    /// Byte array where we store key/value pairs.
    pub fn ptrs(&self) -> &'a [u8] { &self.0[PAGE_HEADER_SIZE..] }

    /// Size of the header.
    pub fn header_size(&self) -> usize {
        if self.is_leaf2() {
            PAGE_HEADER_SIZE
        } else {
            PAGE_BASE + self.lower()
        }
    }

    /// Is this a branch page?
    pub fn is_branch(&self) -> bool {
        (self.flags() & page_flags::BRANCH) != 0
    }

    /// Is this a leaf page?
    pub fn is_leaf(&self) -> bool {
        (self.flags() & page_flags::LEAF) != 0
    }

    /// Is this an overflow page?
    pub fn is_overflow(&self) -> bool {
        (self.flags() & page_flags::OVERFLOW) != 0
    }

    /// Is this a meta page (one of two at the start of the file).
    pub fn is_meta(&self) -> bool {
        (self.flags() & page_flags::META) != 0
    }

    /// Do we need to write this page back to the file?
    pub fn is_dirty(&self) -> bool {
        (self.flags() & page_flags::DIRTY) != 0
    }

    pub fn is_leaf2(&self) -> bool {
        (self.flags() & page_flags::LEAF2) != 0
    }

    pub fn is_subp(&self) -> bool {
        (self.flags() & page_flags::SUBP) != 0
    }

    pub fn is_loose(&self) -> bool {
        (self.flags() & page_flags::LOOSE) != 0
    }

    pub fn is_keep(&self) -> bool {
        (self.flags() & page_flags::KEEP) != 0
    }

    //#define NODEPTR(p, i)	 ((MDB_node *)((char *)(p) + (p)->mp_ptrs[i] + PAGEBASE))
    /// Get a node withing a page or return None
    pub fn node(&self, index: usize) -> Option<Node<'a>> {
        let ptrs = self.ptrs();
        if index > PAGE_SIZE || index*2+2 > ptrs.len() {
            None
        } else {
            let offset = u16::from_le_bytes(ptrs[index*2..index*2+2].try_into().unwrap()) as usize - PAGE_HEADER_SIZE;
            Some(Node::from_bytes(&ptrs[offset..]))
        }
    }

    pub fn meta(&self) -> Result<Meta<'a>, Error> {
        if self.is_meta() {
            Ok(Meta::from_bytes(self.ptrs()))
        } else {
            Err(Error::Corrupted)
        }
    }
}

impl<'a> std::fmt::Debug for Page<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use page_flags::*;
        let dirty = if (self.flags() & DIRTY) != 0 { "dirty" } else { "clean" };
        const LEAF_SUBP : u16 = LEAF|SUBP;
        const LEAF_LEAF2 : u16 = LEAF|LEAF2;
        const LEAF_LEAF2_SUBP : u16 = LEAF|LEAF2|SUBP;
        let num_keys = self.num_keys();
        let page_number = self.page_number();
        match self.flags() & (BRANCH|LEAF|LEAF2|META|OVERFLOW|SUBP) {
            BRANCH => write!(f, "Branch page {page_number} nk={num_keys} d={dirty}"),
            LEAF => write!(f, "Leaf page {page_number} nk={num_keys} d={dirty}"),
            LEAF_SUBP => write!(f, "Sub-page {page_number} nk={num_keys} d={dirty}"),
            LEAF_LEAF2 => write!(f, "LEAF2 page {page_number} nk={num_keys} d={dirty}"),
            LEAF_LEAF2_SUBP => write!(f, "LEAF2 sub-page {page_number} nk={num_keys} d={dirty}"),
            OVERFLOW => write!(f, "Overflow page {}u pages {dirty}", self.overflow_pages()),
            META => write!(f, "{:?}", self.meta().unwrap()),
            _ => write!(f, "Bad page {} flags 0x{:x}", self.page_number(), self.flags()),
        }?;

        for i in 0..self.num_keys() {
            if self.is_leaf2() {
                todo!();
            }
            let node = self.node(i).unwrap();
            let key = node.key();
            let kind = if node.is_sub_data() {
                "sub database"
            } else if node.is_big_data() {
                "big data"
            } else if node.is_dup_data() {
                "dup data"
            } else {
                ""
            };
            if self.is_branch() {
                let page_number = node.page_number();
                write!(f, " [{key:02x?} page={page_number} {kind}]")?;
            } else {
                let data = node.data();
                write!(f, " [{key:02x?} data={data:02x?} {kind}]")?;
            }
        }
        let header_size = self.header_size();
        let unused = self.size_left();
        let flags = self.flags();
        write!(f, " Total: header {header_size} + unused {unused} flags: {flags:04x}")?;
        Ok(())
    }
}

pub struct Node<'a>(&'a [u8]);

mod node_flags {
    pub const BIGDATA : u16 = 0x01; // data put on overflow page
    pub const SUBDATA : u16 = 0x02; // data is a sub-database
    pub const DUPDATA : u16 = 0x04; // data has duplicates
}

const NODE_SIZE : usize = 8;

impl<'a> Node<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Self {
        assert!(bytes.len() >= NODE_SIZE);
        Self(bytes)
    }

    pub fn lohi(&self) -> u32 { u32::from_le_bytes(self.0[0..4].try_into().unwrap()) }
    pub fn flags(&self) -> u16 { u16::from_le_bytes(self.0[4..6].try_into().unwrap()) }
    pub fn key_size(&self) -> usize { u16::from_le_bytes(self.0[6..8].try_into().unwrap()) as usize }

    pub fn is_big_data(&self) -> bool { (self.flags() & node_flags::BIGDATA) != 0 }
    pub fn is_sub_data(&self) -> bool { (self.flags() & node_flags::SUBDATA) != 0 }
    pub fn is_dup_data(&self) -> bool { (self.flags() & node_flags::DUPDATA) != 0 }

    /// Get the size of the data in a leaf node. (NODEDSZ)
    pub fn data_size(&self) -> usize {
        self.lohi().try_into().unwrap()
    }

    // The page number for this branch node.
    pub fn page_number(&self) -> PageNumber {
        let lo : PageNumber = self.lohi().try_into().unwrap();
        let hi : PageNumber = self.flags().try_into().unwrap();
        // assume PGNO_TOPWORD = 32
        lo | (hi << 32)
    }

    pub fn key(&self) -> &'a [u8] {
        &self.0[NODE_SIZE..NODE_SIZE+self.key_size()]
    }

    pub fn data(&self) -> &'a [u8] {
        let offset = NODE_SIZE+self.key_size();
        &self.0[offset..offset+self.data_size()]
    }

}

pub struct Db<'a>(&'a [u8]);

pub const DB_SIZE : usize = 4 + 2 + 2 + 8 + 8 + 8 + 8 + 8;

impl<'a> Db<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Self {
        assert!(bytes.len() == DB_SIZE);
        Self(bytes)
    }

    pub fn pad(&self) -> u32 { u32::from_le_bytes(self.0[0..4].try_into().unwrap()) }
    pub fn flags(&self) -> u16 { u16::from_le_bytes(self.0[4..6].try_into().unwrap()) }
    pub fn depth(&self) -> u16 { u16::from_le_bytes(self.0[6..8].try_into().unwrap()) }
    pub fn branch_pages(&self) -> u64 { u64::from_le_bytes(self.0[8..16].try_into().unwrap()) }
    pub fn leaf_pages(&self) -> u64 { u64::from_le_bytes(self.0[16..24].try_into().unwrap()) }
    pub fn overflow_pages(&self) -> u64 { u64::from_le_bytes(self.0[24..32].try_into().unwrap()) }
    pub fn entries(&self) -> u64 { u64::from_le_bytes(self.0[32..40].try_into().unwrap()) }
    pub fn root(&self) -> PageNumber { PageNumber::from_le_bytes(self.0[40..48].try_into().unwrap()) }
}

impl<'a> std::fmt::Debug for Db<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Db {{ pad={} flags={} depth={} branch_pages={} leaf_pages={} overflow_pages={} entries={} root={} }}",
            self.pad(),
            self.flags(),
            self.depth(),
            self.branch_pages(),
            self.leaf_pages(),
            self.overflow_pages(),
            self.entries(),
            self.root())
    }
}

pub struct Meta<'a>(&'a [u8]);

pub const META_DB_OFFSET : usize = 24;
pub const META_DB_END : usize = META_DB_OFFSET + DB_SIZE*2;
pub const META_SIZE : usize = META_DB_END+16;

impl<'a> Meta<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Self {
        Self(bytes)
    }

    pub fn magic(&self) -> u32 { u32::from_le_bytes(self.0[0..4].try_into().unwrap()) }
    pub fn version(&self) -> u32 { u32::from_le_bytes(self.0[4..8].try_into().unwrap()) }
    pub fn address(&self) -> u64 { u64::from_le_bytes(self.0[8..16].try_into().unwrap()) }
    pub fn map_size(&self) -> u64 { u64::from_le_bytes(self.0[16..24].try_into().unwrap()) }
    pub fn free_db(&self) -> Db<'a> { Db::from_bytes(&self.0[META_DB_OFFSET..META_DB_OFFSET+DB_SIZE]) }
    pub fn main_db(&self) -> Db<'a> { Db::from_bytes(&self.0[META_DB_OFFSET+DB_SIZE..META_DB_OFFSET+DB_SIZE*2]) }
    pub fn last_page(&self) -> u64 { u64::from_le_bytes(self.0[META_DB_END..META_DB_END+8].try_into().unwrap()) }
    pub fn txnid(&self) -> u64 { u64::from_le_bytes(self.0[META_DB_END+8..META_DB_END+16].try_into().unwrap()) }
}

impl<'a> std::fmt::Debug for Meta<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "MetaPage {{ magic={:08x} version={} address={} map_size={} free_db={:?} main_db={:?} last_page={} txnid={} }}",
            self.magic(),
            self.version(),
            self.address(),
            self.map_size(),
            self.free_db(),
            self.main_db(),
            self.last_page(),
            self.txnid())
    }
}

impl<'a> MdbFile<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Self {
        assert!(bytes.len() >= PAGE_SIZE*2);
        Self(bytes)
    }

    pub fn page(&self, idx: PageNumber) -> Result<Page<'a>, Error> {
        let idx = usize::try_from(idx)
            .map_err(|_| Error::PageNotfound)?;

        if self.0.len() >= (idx+1) * PAGE_SIZE {
            Ok(Page::from_bytes(&self.0[idx*PAGE_SIZE..(idx+1)*PAGE_SIZE]))
        } else {
            Err(Error::PageNotfound)
        }
    }

    pub fn cur_meta_page(&self) -> Result<Meta<'a>, Error> {
        let meta0 = self.page(0)?.meta()?;
        let meta1 = self.page(1)?.meta()?;
        if meta0.txnid() > meta1.txnid() {
            Ok(meta0)
        } else {
            Ok(meta1)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use lmdb::{DatabaseFlags, Environment, Transaction, WriteFlags};

    use crate::{Db, MdbFile, EMPTY_ROOT, PAGE_SIZE};


    #[test]
    fn dump_db() -> Result<(), Box<dyn std::error::Error>> {
        let _ = std::fs::remove_dir_all("/tmp/mydb");
        let _ = std::fs::create_dir("/tmp/mydb");
        let env = Environment::new()
            .set_max_dbs(1)
            .open(Path::new("/tmp/mydb"))?;

        println!(r#"begin_rw_txn()"#);
        println!(r#"open_db()"#);
        let db = Environment::create_db(&env, Some("fred"), DatabaseFlags::empty())?;
        let mut tx = env.begin_rw_txn()?;
        println!(r#"tx.put(...)"#);
        let mut cursor = tx.open_rw_cursor(db)?;
        for i in 0..20 {
            let i = 1023 - i;
            let key = format!("{i:04}");
            let key = key.as_bytes();
            cursor.put(&key, &key, WriteFlags::empty())?;
        }
        drop(cursor);
        println!("tx.commit(...)");
        tx.commit()?;

        // let tx = env.begin_ro_txn().unwrap();
        // let x = tx.get(db, b"abc").unwrap();
        // println!("{x:?}");
        // tx.commit().unwrap();

        drop(env);

        let data = std::fs::read("/tmp/mydb/data.mdb").unwrap();
        let db = MdbFile::from_bytes(&data);
        let meta = db.cur_meta_page().unwrap();
        println!("{} pages", data.len() / PAGE_SIZE);
        println!("{:?}", meta);
        let root_idx = meta.main_db().root();
        if root_idx != EMPTY_ROOT {
            let root = db.page(root_idx).unwrap();
            println!("root={root:?}");
            // let db2 = Db::from_bytes(root.node(0).unwrap().data());
            // println!("db2={db2:?}");
        }

        // println!("m0={:?}", db.meta_page(0));
        // println!("m1={:?}", db.meta_page(1));
        // for p in db.pages() {
        //     println!("{p:?}");
        // }
        Ok(())
    }
}
