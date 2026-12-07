//! Zobrist keys: fixed random numbers XORed together to hash a position.
//! Generated at compile time from a fixed seed.

pub struct Zobrist {
    /// Indexed by colour, piece type, square.
    pub piece: [[[u64; 64]; 6]; 2],
    /// Indexed by the 4-bit castling-rights value.
    pub castling: [u64; 16],
    /// Indexed by the file of the en passant square.
    pub ep_file: [u64; 8],
    /// XORed in when Black is to move.
    pub side: u64,
}

const fn splitmix(state: u64) -> (u64, u64) {
    let next = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = next;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    (next, z ^ (z >> 31))
}

impl Zobrist {
    const fn new() -> Zobrist {
        let mut z = Zobrist { piece: [[[0; 64]; 6]; 2], castling: [0; 16], ep_file: [0; 8], side: 0 };
        let mut state = 0x4C55_4654u64; // "LUFT"
        let mut color = 0;
        while color < 2 {
            let mut kind = 0;
            while kind < 6 {
                let mut sq = 0;
                while sq < 64 {
                    let (next, value) = splitmix(state);
                    state = next;
                    z.piece[color][kind][sq] = value;
                    sq += 1;
                }
                kind += 1;
            }
            color += 1;
        }
        let mut i = 0;
        while i < 16 {
            let (next, value) = splitmix(state);
            state = next;
            z.castling[i] = value;
            i += 1;
        }
        let mut i = 0;
        while i < 8 {
            let (next, value) = splitmix(state);
            state = next;
            z.ep_file[i] = value;
            i += 1;
        }
        let (_, value) = splitmix(state);
        z.side = value;
        z
    }
}

pub static ZOBRIST: Zobrist = Zobrist::new();
