#![allow(unused_labels)]
#![allow(non_camel_case_types)]
#![allow(clippy::type_complexity)]
#![feature(const_trait_impl)]
#![feature(const_cmp)]
#![feature(const_convert)]

pub use engine::core::r#move::UciMove;
use engine::core::{
    bitboard::Bitboard,
    castling::CastlingSide,
    color::{Color, colors},
    coordinates::{CompassRose, EpCaptureSquare, EpTargetSquare, Square, castling as castling_utils, compass_rose, files, pawn_utils},
    move_iter::{bishop, king, knight, pawn, rook, sliding_piece::SlidingAttacks},
    piece::{Piece, PieceType, PromoPieceType, piece_type, promo_piece_type},
    position::{FenExport, FenImport, FenParseError, FenParts, FenSource, PieceInfo},
};
use engine::core::{castling::castling_sides::*, color::colors::*};
use engine::uci::tokens::Tokenizer;
use ghost_cell::{GhostCell, GhostToken};
use std::marker::PhantomData;
pub type RtMove = engine::core::r#move::Move;
pub type RtTurn = engine::core::turn::Turn;
pub type RtCastling = engine::core::castling::CastlingRights;

pub trait Turn {
    type Next: Turn;
    type Prev: Turn;

    const COLOR: Color;

    type Castling_TakeK<C: Castling>: Castling;
    type Castling_TakeQ<C: Castling>: Castling;
}

pub mod turns {
    use super::*;

    pub struct White;
    pub struct Black;

    impl Turn for White {
        type Next = Black;
        type Prev = Black;
        const COLOR: Color = colors::WHITE;

        type Castling_TakeK<C: Castling> = C::Take_WK;
        type Castling_TakeQ<C: Castling> = C::Take_WQ;
    }

    impl Turn for Black {
        type Next = White;
        type Prev = White;
        const COLOR: Color = colors::BLACK;

        type Castling_TakeK<C: Castling> = C::Take_BK;
        type Castling_TakeQ<C: Castling> = C::Take_BQ;
    }
}

/// QUEEN_WHITE=0b0001, QUEEN_BLACK=0b0010, KING_WHITE=0b0100, KING_BLACK=0b1000.
#[allow(non_camel_case_types)]
#[rustfmt::skip]
pub const trait Castling {
    type Take_WK: Castling;
    type Take_WQ: Castling;
    type Take_BK: Castling;
    type Take_BQ: Castling;

    const RIGHTS: RtCastling;
    fn has_w_q() -> bool { Self::RIGHTS.is_true(QUEEN_SIDE, WHITE) }
    fn has_b_q() -> bool { Self::RIGHTS.is_true(QUEEN_SIDE, BLACK) }
    fn has_w_k() -> bool { Self::RIGHTS.is_true(KING_SIDE, WHITE) }
    fn has_b_k() -> bool { Self::RIGHTS.is_true(KING_SIDE, BLACK) }
    fn has_any() -> bool { Self::RIGHTS.is_empty() }
    fn has_w() -> bool { Self::RIGHTS.v() & RtCastling::PAT_WHITE != 0 }
    fn has_b() -> bool { Self::RIGHTS.v() & RtCastling::PAT_BLACK != 0 }
    fn has_color<T: Turn>() -> bool {
        if T::COLOR == WHITE { Self::has_w() } else { Self::has_b() }
    }
    fn has_k<T: Turn>() -> bool { Self::RIGHTS.is_true(KING_SIDE, T::COLOR) }
    fn has_q<T: Turn>() -> bool { Self::RIGHTS.is_true(QUEEN_SIDE, T::COLOR) }

    type Take_Q<T: Turn>: Castling;
    type Take_K<T: Turn>: Castling;

    /// The next castling state after a move M is played.
    type Next<M: Move, T: Turn>: Castling;

    /// This state with only `T`'s own rights left.
    type OnlyOf<T: Turn>: Castling;
}

pub mod castling {

    use super::*;

    // The `Castling` type table below hard-codes this bit layout; fail the
    // build if nephrid's `CastlingRights` ever changes it.
    use static_assertions::const_assert_eq;
    const_assert_eq!(RtCastling::PAT_WHITE_QUEEN, 0b0001);
    const_assert_eq!(RtCastling::PAT_BLACK_QUEEN, 0b0010);
    const_assert_eq!(RtCastling::PAT_WHITE_KING, 0b0100);
    const_assert_eq!(RtCastling::PAT_BLACK_KING, 0b1000);

    macro_rules! impl_castling_states {
        ($( ($st:ident, $t1000:ident, $t0100:ident, $t0010:ident, $t0001:ident, $rights:literal) ),* $(,)?) => {
            $(
                pub struct $st;
                impl Castling for $st {
                    type Take_WQ = $t0001;
                    type Take_BQ = $t0010;
                    type Take_WK = $t0100;
                    type Take_BK = $t1000;
                    const RIGHTS: RtCastling = unsafe { RtCastling::from_v($rights) };
                    type Take_K<T: Turn> = <T as Turn>::Castling_TakeK<Self>;
                    type Take_Q<T: Turn> = <T as Turn>::Castling_TakeQ<Self>;
                    type Next<M: Move, T: Turn> = <M::Flag as MoveFlag>::ApplyCastling<Self, T>;
                    type OnlyOf<T: Turn> = <<Self as Castling>::Take_K<T::Next> as Castling>::Take_Q<T::Next>;
                }
            )*
        };
    }

    impl_castling_states! {
        (_0000, _0000, _0000, _0000, _0000, 0b0000),
        (_0001, _0001, _0001, _0001, _0000, 0b0001),
        (_0010, _0010, _0010, _0000, _0010, 0b0010),
        (_0011, _0011, _0011, _0001, _0010, 0b0011),
        (_0100, _0100, _0000, _0100, _0100, 0b0100),
        (_0101, _0101, _0001, _0101, _0100, 0b0101),
        (_0110, _0110, _0010, _0100, _0110, 0b0110),
        (_0111, _0111, _0011, _0101, _0110, 0b0111),
        (_1000, _0000, _1000, _1000, _1000, 0b1000),
        (_1001, _0001, _1001, _1001, _1000, 0b1001),
        (_1010, _0010, _1010, _1000, _1010, 0b1010),
        (_1011, _0011, _1011, _1001, _1010, 0b1011),
        (_1100, _0100, _1000, _1100, _1100, 0b1100),
        (_1101, _0101, _1001, _1101, _1100, 0b1101),
        (_1110, _0110, _1010, _1100, _1110, 0b1110),
        (_1111, _0111, _1011, _1101, _1110, 0b1111),
    }
}

pub trait EpSquare {
    type Next<M: Move>: EpSquare;
    const AVAILABLE: bool;
}
pub mod ep_squares {
    pub struct None;
    pub struct Some;
}
impl EpSquare for ep_squares::None {
    type Next<M: Move> = <M::Flag as MoveFlag>::ApplyEp;
    const AVAILABLE: bool = false;
}
impl EpSquare for ep_squares::Some {
    type Next<M: Move> = <M::Flag as MoveFlag>::ApplyEp;
    const AVAILABLE: bool = true;
}

pub trait Move: Copy + UciMove {
    type Flag: MoveFlag;

    fn from(&self) -> Square;
    fn to(&self) -> Square;
}

pub struct MoveValue<F: MoveFlag> {
    pub from: Square,
    pub to: Square,
    _flag: PhantomData<F>,
}

impl<F: MoveFlag> Clone for MoveValue<F> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<F: MoveFlag> Copy for MoveValue<F> {}
impl<F: MoveFlag> Move for MoveValue<F> {
    type Flag = F;
    fn from(&self) -> Square {
        self.from
    }
    fn to(&self) -> Square {
        self.to
    }
}

/// Indices into `Board::pieces[color]`.
mod pt {
    pub const PAWN: usize = 0;
    pub const KNIGHT: usize = 1;
    pub const BISHOP: usize = 2;
    pub const ROOK: usize = 3;
    pub const QUEEN: usize = 4;
    pub const KING: usize = 5;
}

/// nephrid's piece type for each `pt` index.
const PIECE_TYPES: [PieceType; 6] = [
    piece_type::PAWN,
    piece_type::KNIGHT,
    piece_type::BISHOP,
    piece_type::ROOK,
    piece_type::QUEEN,
    piece_type::KING,
];

/// The board: one bitboard per color and piece type, the two color
/// occupancies, and the runtime en-passant square. Turn, castling rights and
/// en-passant availability live in `Pos`'s type parameters. Moves are made in
/// place: knowing the moved piece's type at compile time makes a move a few
/// XORs on known bitboards, which unmake repeats to undo it. There is no
/// square-by-square piece array to maintain.
#[derive(Clone, Copy)]
pub struct Board {
    pieces: [[Bitboard; 6]; 2],
    colors: [Bitboard; 2],
    ep_square: EpCaptureSquare,
}

/// What every move restores: the en-passant square it replaced.
#[derive(Clone, Copy)]
pub struct Undo {
    prev_ep: EpCaptureSquare,
}

/// A capture's undo also holds the captured piece's type. Only capture flags
/// produce one, so unmake never has to ask whether something was captured. The
/// square follows from the move (`to`, or behind it for en passant).
#[derive(Clone, Copy)]
pub struct CaptureUndo {
    base: Undo,
    captured: usize,
}

const fn xor(a: Bitboard, b: Bitboard) -> Bitboard {
    Bitboard { v: a.v ^ b.v }
}

impl Board {
    fn from_piece_info(info: &PieceInfo, ep_square: EpCaptureSquare) -> Board {
        let side = |color: Color| PIECE_TYPES.map(|t| info.get_bitboard(t, color));
        Board {
            pieces: [side(WHITE), side(BLACK)],
            colors: [info.get_color_bb(WHITE), info.get_color_bb(BLACK)],
            ep_square,
        }
    }

    fn to_piece_info(self) -> PieceInfo {
        let mut info = PieceInfo::default();
        for color in [WHITE, BLACK] {
            for (i, t) in PIECE_TYPES.into_iter().enumerate() {
                for sq in self.pieces[color.index()][i] {
                    info.put_piece(sq, Piece::from((color, t)), &mut ());
                }
            }
        }
        info
    }

    fn occupancy(&self) -> Bitboard {
        self.colors[0] | self.colors[1]
    }

    /// Flips `squares` in `color`'s piece board `pt` and its color board.
    /// Flipping the same squares again undoes it, which is all unmake does.
    #[inline(always)]
    fn toggle(&mut self, color: Color, pt: usize, squares: Bitboard) {
        self.pieces[color.index()][pt] = xor(self.pieces[color.index()][pt], squares);
        self.colors[color.index()] = xor(self.colors[color.index()], squares);
    }

    /// The type of `color`'s piece on `sq`. Only for captures: make records it
    /// so unmake can put the piece back.
    #[inline(always)]
    fn piece_type_at(&self, color: Color, sq: Square) -> usize {
        let bb = Bitboard::from(sq);
        // A king is never captured, so the search stops at the queen.
        let pieces = &self.pieces[color.index()][pt::PAWN..pt::KING];
        let i = pieces.iter().position(|&p| !(p & bb).is_empty());
        // SAFETY: legal moves only capture an enemy piece, never the king.
        pt::PAWN + unsafe { i.unwrap_unchecked() }
    }

    /// Starts a move: the en-passant square is cleared and kept for unmake.
    fn begin_move(&mut self) -> Undo {
        let prev_ep = self.ep_square;
        self.ep_square = EpCaptureSquare::none();
        Undo { prev_ep }
    }

    fn end_move(&mut self, undo: Undo) {
        self.ep_square = undo.prev_ep;
    }

    /// Debug FEN. `turn` and `castling` are passed in because they live in
    /// `Pos`'s type, not in `Board`. Clocks aren't tracked, so they print as `0 1`.
    pub fn to_fen(self, turn: RtTurn, castling: RtCastling) -> String {
        FenExport(&BoardFen(self.to_piece_info(), self.ep_square, turn, castling)).to_string()
    }
}

/// A board that satisfies every invariant move generation relies on. The field
/// is private and `parse` is the only constructor, so holding one proves the
/// checks ran. Legal moves preserve the invariants (a king is never captured;
/// a castling right is cleared when its king or rook leaves home or the rook
/// is captured), so `fold_moves` trusts them at every depth instead of
/// re-checking at every node.
pub struct LegalBoard(Board);

/// Why a FEN doesn't describe a position move generation can start from.
#[derive(Debug)]
pub enum PositionError {
    Fen(FenParseError),
    KingCount {
        side: RtSide,
        count: u32,
    },
    /// The side that just moved left its own king in check.
    OpponentInCheck,
    PawnOnBackRank(Square),
    /// A castling right without its king and rook on their home squares.
    CastlingWithoutPieces {
        side: RtSide,
        wing: CastlingSide,
    },
    /// The en-passant square doesn't follow a double pawn push.
    InvalidEpSquare(Square),
}

impl From<FenParseError> for PositionError {
    fn from(e: FenParseError) -> Self {
        PositionError::Fen(e)
    }
}

impl LegalBoard {
    /// Parses a FEN and checks the invariants move generation relies on.
    /// Returns the side to move and the castling rights alongside, which
    /// `perft_fen` turns into `Pos`'s type parameters.
    pub fn parse(fen: &str) -> Result<(LegalBoard, RtSide, RtCastling), PositionError> {
        let (pieces, ep_square, side, castling) = parse_fen(fen)?;
        let pieces = &pieces;
        let us = side.color();
        let them = !us;
        let occ = pieces.get_occupancy();

        for color in [us, them] {
            let count = pieces.get_bitboard(piece_type::KING, color).pop_cnt();
            if count != 1 {
                return Err(PositionError::KingCount {
                    side: RtSide::from(color),
                    count,
                });
            }
        }

        if let Some(their_king) = pieces.get_bitboard(piece_type::KING, them).lsb()
            && !attackers_to(their_king, occ, us, &PIECE_TYPES.map(|t| pieces.get_bitboard(t, us))).is_empty()
        {
            return Err(PositionError::OpponentInCheck);
        }

        let back_ranks = Bitboard::from(castling_utils::castling_rank(WHITE)) | Bitboard::from(castling_utils::castling_rank(BLACK));
        if let Some(sq) = (pieces.get_piece_bb(piece_type::PAWN) & back_ranks).lsb() {
            return Err(PositionError::PawnOnBackRank(sq));
        }

        for color in [WHITE, BLACK] {
            let rank = castling_utils::castling_rank(color);
            let king_home = Bitboard::from(Square::from((files::E, rank)));
            for (wing, rook_file) in [(KING_SIDE, files::H), (QUEEN_SIDE, files::A)] {
                let rook_home = Bitboard::from(Square::from((rook_file, rank)));
                let pieces_home = !(pieces.get_bitboard(piece_type::KING, color) & king_home).is_empty()
                    && !(pieces.get_bitboard(piece_type::ROOK, color) & rook_home).is_empty();
                if castling.is_true(wing, color) && !pieces_home {
                    return Err(PositionError::CastlingWithoutPieces {
                        side: RtSide::from(color),
                        wing,
                    });
                }
            }
        }

        // The capture square holds the pawn that just double-pushed: it must be
        // on that push's destination rank, with the two squares it passed empty.
        if let Some(cap) = ep_square.v() {
            let cap_bb = Bitboard::from(cap);
            let push_rank = pawn_utils::forward(Bitboard::from(pawn_utils::start_rank(them)), pawn_utils::double_step(them));
            let passed = pawn_utils::backward(cap_bb, pawn_utils::single_step(them)) | pawn_utils::backward(cap_bb, pawn_utils::double_step(them));
            let is_their_pawn = !(pieces.get_bitboard(piece_type::PAWN, them) & cap_bb).is_empty();
            if (push_rank & cap_bb).is_empty() || !is_their_pawn || !(passed & occ).is_empty() {
                return Err(PositionError::InvalidEpSquare(cap));
            }
        }

        Ok((LegalBoard(Board::from_piece_info(pieces, ep_square)), side, castling))
    }
}

/// Adapter giving the board (as nephrid's `PieceInfo`) plus the type-level
/// turn and castling rights the shape `FenExport` wants.
struct BoardFen(PieceInfo, EpCaptureSquare, RtTurn, RtCastling);

impl FenSource for BoardFen {
    fn pieces(&self) -> &PieceInfo {
        &self.0
    }
    fn turn(&self) -> RtTurn {
        self.2
    }
    fn castling(&self) -> RtCastling {
        self.3
    }
    // the stored color is that of the pawn being captured, i.e. the side not to move
    fn ep_target(&self) -> EpTargetSquare {
        EpTargetSquare::from((self.1, !self.2))
    }
}

/// The square `dir` away from `sq`, by arithmetic instead of shifting a
/// bitboard and searching it for the bit.
///
/// # Safety
/// The result must be on the board: `sq` was reached from an on-board square
/// by stepping `-dir` (a shift that dropped no bit).
const unsafe fn offset(sq: Square, dir: CompassRose) -> Square {
    // SAFETY: the caller guarantees the result is on the board.
    unsafe { Square::from_v(sq.v().wrapping_add_signed(dir.v())) }
}

/// Where the pawn captured en passant stands: one step behind `to`, the
/// capturing pawn's landing square.
fn ep_capture_square(to: Square, us: Color) -> Square {
    // SAFETY: `to` is the en-passant target on rank 3 or 6, so one step
    // back toward the capturer's own side stays on the board.
    unsafe { offset(to, pawn_utils::single_step(us).neg()) }
}

pub trait MoveFlag {
    /// The castling state after a move carrying this flag is played.
    type ApplyCastling<C: Castling, T: Turn>: Castling;

    /// The en-passant state after this move.
    type ApplyEp: EpSquare;

    /// What `make` hands back for `unmake`: `CaptureUndo` for captures, `Undo`
    /// otherwise.
    type Undo: Copy;

    /// The `pt` index of the piece a promotion turns the pawn into, for
    /// printing the move.
    const PROMOTES_TO: Option<usize> = None;

    fn make(board: &mut Board, from: Square, to: Square, us: Color) -> Self::Undo;
    fn unmake(board: &mut Board, from: Square, to: Square, us: Color, undo: Self::Undo);
}

/// A piece type at the type level, so a move's flag says which piece board it
/// changes.
pub trait PieceKind {
    const PT: usize;
}

mod move_flags {
    use super::*;

    macro_rules! piece_kinds {
        ($($name:ident = $pt:expr),*) => {$(
            pub struct $name;
            impl PieceKind for $name {
                const PT: usize = $pt;
            }
        )*};
    }
    piece_kinds!(
        Pawn = pt::PAWN,
        Knight = pt::KNIGHT,
        Bishop = pt::BISHOP,
        Rook = pt::ROOK,
        Queen = pt::QUEEN,
        King = pt::KING
    );

    /// A `P` moves to an empty square.
    pub struct Quiet<P>(PhantomData<P>);
    /// A `P` captures on `to`.
    pub struct Capture<P>(PhantomData<P>);
    /// A `P` captures the opponent's queenside rook on its home square.
    pub struct CaptureRookQueenside<P>(PhantomData<P>);
    /// A `P` captures the opponent's kingside rook on its home square.
    pub struct CaptureRookKingside<P>(PhantomData<P>);
    pub struct DoublePawnPush;
    pub struct EnPassant;
    /// A pawn promotes to a `P` on an empty square.
    pub struct Promotion<P>(PhantomData<P>);
    /// A pawn captures and promotes to a `P`.
    pub struct CapturePromotion<P>(PhantomData<P>);
    pub struct KingCastle;
    pub struct QueenCastle;

    fn from_to(from: Square, to: Square) -> Bitboard {
        Bitboard::from(from) | Bitboard::from(to)
    }

    /// Make and unmake of a capture of whatever stands on `$cap` (a square
    /// expression over `to` and `us`), with `$our_move` as our side's part.
    macro_rules! capture_ops {
        ($cap:expr, |$b:ident, $from:ident, $to:ident, $us:ident| $our_move:block) => {
            type Undo = CaptureUndo;
            fn make($b: &mut Board, $from: Square, $to: Square, $us: Color) -> CaptureUndo {
                let cap = $cap;
                let captured = $b.piece_type_at(!$us, cap);
                $b.toggle(!$us, captured, Bitboard::from(cap));
                let base = $b.begin_move();
                $our_move
                CaptureUndo { base, captured }
            }
            fn unmake($b: &mut Board, $from: Square, $to: Square, $us: Color, undo: CaptureUndo) {
                let cap = $cap;
                $our_move
                $b.toggle(!$us, undo.captured, Bitboard::from(cap));
                $b.end_move(undo.base);
            }
        };
    }

    /// Make and unmake of a non-capture: `$our_move` flips the same squares
    /// both ways.
    macro_rules! quiet_ops {
        (|$b:ident, $from:ident, $to:ident, $us:ident| $our_move:block) => {
            type Undo = Undo;
            fn make($b: &mut Board, $from: Square, $to: Square, $us: Color) -> Undo {
                let undo = $b.begin_move();
                $our_move
                undo
            }
            fn unmake($b: &mut Board, $from: Square, $to: Square, $us: Color, undo: Undo) {
                $our_move
                $b.end_move(undo);
            }
        };
    }

    impl<P: PieceKind> MoveFlag for Quiet<P> {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::None;
        quiet_ops!(|b, from, to, us| {
            b.toggle(us, P::PT, from_to(from, to));
        });
    }

    impl<P: PieceKind> MoveFlag for Capture<P> {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::None;
        capture_ops!(to, |b, from, to, us| {
            b.toggle(us, P::PT, from_to(from, to));
        });
    }

    impl<P: PieceKind> MoveFlag for CaptureRookQueenside<P> {
        type ApplyCastling<C: Castling, T: Turn> = C::Take_Q<T::Next>;
        type ApplyEp = ep_squares::None;
        capture_ops!(to, |b, from, to, us| {
            b.toggle(us, P::PT, from_to(from, to));
        });
    }

    impl<P: PieceKind> MoveFlag for CaptureRookKingside<P> {
        type ApplyCastling<C: Castling, T: Turn> = C::Take_K<T::Next>;
        type ApplyEp = ep_squares::None;
        capture_ops!(to, |b, from, to, us| {
            b.toggle(us, P::PT, from_to(from, to));
        });
    }

    impl MoveFlag for DoublePawnPush {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::Some;
        type Undo = Undo;
        fn make(board: &mut Board, from: Square, to: Square, us: Color) -> Undo {
            let undo = board.begin_move();
            board.toggle(us, pt::PAWN, from_to(from, to));
            // SAFETY: the capture square is the double-pushed pawn's square.
            board.ep_square = unsafe { EpCaptureSquare::some(to) };
            undo
        }
        fn unmake(board: &mut Board, from: Square, to: Square, us: Color, undo: Undo) {
            board.toggle(us, pt::PAWN, from_to(from, to));
            board.end_move(undo);
        }
    }

    impl MoveFlag for EnPassant {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::None;
        capture_ops!(ep_capture_square(to, us), |b, from, to, us| {
            b.toggle(us, pt::PAWN, from_to(from, to));
        });
    }

    impl<P: PieceKind> MoveFlag for Promotion<P> {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::None;
        const PROMOTES_TO: Option<usize> = Some(P::PT);
        quiet_ops!(|b, from, to, us| {
            b.toggle(us, pt::PAWN, Bitboard::from(from));
            b.toggle(us, P::PT, Bitboard::from(to));
        });
    }

    impl<P: PieceKind> MoveFlag for CapturePromotion<P> {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::None;
        const PROMOTES_TO: Option<usize> = Some(P::PT);
        capture_ops!(to, |b, from, to, us| {
            b.toggle(us, pt::PAWN, Bitboard::from(from));
            b.toggle(us, P::PT, Bitboard::from(to));
        });
    }

    impl MoveFlag for KingCastle {
        type ApplyCastling<C: Castling, T: Turn> = <<C as Castling>::Take_K<T> as Castling>::Take_Q<T>;
        type ApplyEp = ep_squares::None;
        quiet_ops!(|b, from, to, us| {
            let rank = castling_utils::castling_rank(us);
            b.toggle(us, pt::KING, from_to(from, to));
            b.toggle(us, pt::ROOK, from_to(Square::from((files::H, rank)), Square::from((files::F, rank))));
        });
    }

    impl MoveFlag for QueenCastle {
        type ApplyCastling<C: Castling, T: Turn> = <<C as Castling>::Take_K<T> as Castling>::Take_Q<T>;
        type ApplyEp = ep_squares::None;
        quiet_ops!(|b, from, to, us| {
            let rank = castling_utils::castling_rank(us);
            b.toggle(us, pt::KING, from_to(from, to));
            b.toggle(us, pt::ROOK, from_to(Square::from((files::A, rank)), Square::from((files::D, rank))));
        });
    }

    // Wrappers that drop castling rights from the type-level `C` on top of
    // the wrapped flag, so `C` stays exact: a right is in `C` iff its king and
    // rook never left home and the rook wasn't captured. The board update is
    // the wrapped flag's.
    macro_rules! delegate_to_wrapped {
        () => {
            type ApplyEp = F::ApplyEp;
            type Undo = F::Undo;
            const PROMOTES_TO: Option<usize> = F::PROMOTES_TO;
            fn make(board: &mut Board, from: Square, to: Square, us: Color) -> Self::Undo {
                F::make(board, from, to, us)
            }
            fn unmake(board: &mut Board, from: Square, to: Square, us: Color, undo: Self::Undo) {
                F::unmake(board, from, to, us, undo)
            }
        };
    }

    /// A king move: the mover loses both rights.
    pub struct KingMove<F>(PhantomData<F>);
    impl<F: MoveFlag> MoveFlag for KingMove<F> {
        type ApplyCastling<C: Castling, T: Turn> = <<F::ApplyCastling<C, T> as Castling>::Take_K<T> as Castling>::Take_Q<T>;
        delegate_to_wrapped!();
    }

    /// The kingside rook leaving its home square: the mover loses that right.
    pub struct RookLeavesK<F>(PhantomData<F>);
    impl<F: MoveFlag> MoveFlag for RookLeavesK<F> {
        type ApplyCastling<C: Castling, T: Turn> = <F::ApplyCastling<C, T> as Castling>::Take_K<T>;
        delegate_to_wrapped!();
    }

    /// The queenside rook leaving its home square: the mover loses that right.
    pub struct RookLeavesQ<F>(PhantomData<F>);
    impl<F: MoveFlag> MoveFlag for RookLeavesQ<F> {
        type ApplyCastling<C: Castling, T: Turn> = <F::ApplyCastling<C, T> as Castling>::Take_Q<T>;
        delegate_to_wrapped!();
    }

    /// A promotion capturing the opponent's kingside home rook.
    pub struct TakesRookK<F>(PhantomData<F>);
    impl<F: MoveFlag> MoveFlag for TakesRookK<F> {
        type ApplyCastling<C: Castling, T: Turn> = <F::ApplyCastling<C, T> as Castling>::Take_K<T::Next>;
        delegate_to_wrapped!();
    }

    /// A promotion capturing the opponent's queenside home rook.
    pub struct TakesRookQ<F>(PhantomData<F>);
    impl<F: MoveFlag> MoveFlag for TakesRookQ<F> {
        type ApplyCastling<C: Castling, T: Turn> = <F::ApplyCastling<C, T> as Castling>::Take_Q<T::Next>;
        delegate_to_wrapped!();
    }
}

pub struct Pos<'a, 'id, Turn, Castling, EpSquare> {
    _turn: PhantomData<Turn>,
    _castling: PhantomData<Castling>,
    _ep_square: PhantomData<EpSquare>,

    board: &'a GhostCell<'id, LegalBoard>,
}

impl<T, C, Ep> Clone for Pos<'_, '_, T, C, Ep> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T, C, Ep> Copy for Pos<'_, '_, T, C, Ep> {}

impl<'a, 'id, T, C, Ep> Pos<'a, 'id, T, C, Ep> {
    /// Private: only `perft_fen` builds a `Pos`, choosing `T`, `C` and `Ep` from
    /// the same parse that produced the board, so the type state matches it.
    fn new(board: &'a GhostCell<'id, LegalBoard>) -> Self {
        Pos {
            _turn: PhantomData,
            _castling: PhantomData,
            _ep_square: PhantomData,
            board,
        }
    }
}

impl<'a, 'id, T: Turn, C: Castling, Ep: EpSquare> Pos<'a, 'id, T, C, Ep> {
    /// The same position with the opponent's castling rights dropped from the
    /// type. Only for code that doesn't make moves (the leaf counter), which
    /// can't tell the difference: it halves the castling bits its copies are
    /// compiled for, so 4 copies per side and `Ep` instead of 16.
    fn without_their_castling(self) -> Pos<'a, 'id, T, C::OnlyOf<T>, Ep> {
        Pos {
            _turn: PhantomData,
            _castling: PhantomData,
            _ep_square: PhantomData,
            board: self.board,
        }
    }

    fn make_move<M: Move>(
        &self,
        m: M,
        token: &mut GhostToken<'id>,
    ) -> (Pos<'a, 'id, T::Next, C::Next<M, T>, Ep::Next<M>>, <M::Flag as MoveFlag>::Undo) {
        let board = &mut self.board.borrow_mut(token).0;
        let undo = <M::Flag as MoveFlag>::make(board, m.from(), m.to(), T::COLOR);
        (
            Pos {
                _turn: PhantomData,
                _castling: PhantomData,
                _ep_square: PhantomData,
                board: self.board,
            },
            undo,
        )
    }

    fn unmake_move<M: Move>(&self, m: M, undo: <M::Flag as MoveFlag>::Undo, token: &mut GhostToken<'id>) {
        let board = &mut self.board.borrow_mut(token).0;
        // `T` is the side to move after the move was made, so the mover is the previous side.
        <M::Flag as MoveFlag>::unmake(board, m.from(), m.to(), T::Prev::COLOR, undo);
    }
}

trait MoveVisitor<'id, B> {
    fn invoke<M: Move>(&mut self, acc: B, m: M, token: &mut GhostToken<'id>) -> B;

    /// Visitors that only count moves set this, and `fold_moves` then adds
    /// whole target sets with one popcount instead of looping over their bits.
    /// The loop exits are the main source of branch mispredictions, and the
    /// const lets the compiler drop whichever path a visitor doesn't use.
    const BULK: bool = false;

    /// Adds `n` moves at once. Only called when `BULK` is true.
    fn add_count(&mut self, _acc: B, _n: u32) -> B {
        unreachable!("add_count called on a visitor without BULK")
    }
}

pub fn perft<'a, 'id, T: Turn, C: Castling, Ep: EpSquare>(pos: Pos<'a, 'id, T, C, Ep>, token: &mut GhostToken<'id>, depth: u8) -> u64 {
    if depth == 0 {
        return 1;
    }

    struct Counter<'a, 'id, T, C, Ep> {
        pos: Pos<'a, 'id, T, C, Ep>,
        depth: u8,
    }

    impl<'a, 'id, T: Turn, C: Castling, Ep: EpSquare> MoveVisitor<'id, u64> for Counter<'a, 'id, T, C, Ep> {
        fn invoke<M: Move>(&mut self, count: u64, m: M, token: &mut GhostToken<'id>) -> u64 {
            let (next, undo) = self.pos.make_move(m, token);
            let count = count + perft(next, token, self.depth - 1);
            next.unmake_move(m, undo, token);
            count
        }
    }

    // Bulk counting: at the last ply every generated move is legal, so count
    // them instead of making and unmaking each leaf.
    struct LeafCounter;

    impl<'id> MoveVisitor<'id, u64> for LeafCounter {
        fn invoke<M: Move>(&mut self, count: u64, _m: M, _token: &mut GhostToken<'id>) -> u64 {
            count + 1
        }

        const BULK: bool = true;

        fn add_count(&mut self, count: u64, n: u32) -> u64 {
            count + n as u64
        }
    }

    // Not inlined, so the few leaf copies are shared by every `perft` copy
    // instead of one inlined into each (the leaves are most of the time, and
    // those copies crowd the instruction cache).
    #[inline(never)]
    fn count_leaves<'a, 'id, T: Turn, C: Castling, Ep: EpSquare>(pos: Pos<'a, 'id, T, C, Ep>, token: &mut GhostToken<'id>) -> u64 {
        fold_moves(pos, 0, LeafCounter, token)
    }

    if depth == 1 {
        return count_leaves(pos.without_their_castling(), token);
    }

    fold_moves(pos, 0, Counter { pos, depth }, token)
}

/// Prints moves with nephrid's UCI notation.
impl<F: MoveFlag> UciMove for MoveValue<F> {
    fn uci_from(&self) -> Square {
        self.from
    }
    fn uci_to(&self) -> Square {
        self.to
    }
    fn uci_promotion(&self) -> Option<PromoPieceType> {
        F::PROMOTES_TO.map(|p| match p {
            pt::KNIGHT => promo_piece_type::KNIGHT,
            pt::BISHOP => promo_piece_type::BISHOP,
            pt::ROOK => promo_piece_type::ROOK,
            pt::QUEEN => promo_piece_type::QUEEN,
            _ => unreachable!("promotions are to N, B, R or Q"),
        })
    }
}

/// Receives the root moves of a split perft (`perft_divide_fen`). A trait with
/// a generic method rather than a closure, because every move flag is its own
/// type.
pub trait DivideVisitor {
    /// `m` is a legal root move and `nodes` the perft count below it. Print
    /// the move with `m.uci()`.
    fn visit<M: UciMove>(&mut self, m: &M, nodes: u64);
}

/// Perft split by root move: hands each legal move and the node count below it
/// to `visitor`, in generation order, and returns the total. At depth 0 there
/// are no moves to split by and the total is 1.
fn divide<'a, 'id, T: Turn, C: Castling, Ep: EpSquare, V: DivideVisitor>(
    pos: Pos<'a, 'id, T, C, Ep>,
    token: &mut GhostToken<'id>,
    depth: u8,
    visitor: &mut V,
) -> u64 {
    if depth == 0 {
        return 1;
    }

    struct Divider<'a, 'id, 'v, T, C, Ep, V> {
        pos: Pos<'a, 'id, T, C, Ep>,
        depth: u8,
        visitor: &'v mut V,
    }

    impl<'a, 'id, T: Turn, C: Castling, Ep: EpSquare, V: DivideVisitor> MoveVisitor<'id, u64> for Divider<'a, 'id, '_, T, C, Ep, V> {
        fn invoke<M: Move>(&mut self, total: u64, m: M, token: &mut GhostToken<'id>) -> u64 {
            let (next, undo) = self.pos.make_move(m, token);
            let nodes = perft(next, token, self.depth - 1);
            next.unmake_move(m, undo, token);
            self.visitor.visit(&m, nodes);
            total + nodes
        }
    }

    fold_moves(pos, 0, Divider { pos, depth, visitor }, token)
}

/// Pieces of `by` that attack `to`, given the occupancy `occ`.
fn attackers_to(to: Square, occ: Bitboard, by: Color, p: &[Bitboard; 6]) -> Bitboard {
    (rook::Rook::lookup_attacks(to, occ) & (p[3] | p[4]))
        | (bishop::Bishop::lookup_attacks(to, occ) & (p[2] | p[4]))
        | (knight::lookup_attacks(to) & p[1])
        | (king::lookup_attacks(to) & p[5])
        | (pawn::lookup_attacks(to, !by) & p[0])
}

/// With more king targets than this, `fold_moves` builds one enemy attack map
/// instead of testing each target. Chosen by benchmarking.
const KING_TARGETS_TESTED_ONE_BY_ONE: u32 = 2;

fn fold_moves<'a, 'id, T: Turn, C: Castling, Ep: EpSquare, B, V>(
    pos: Pos<'a, 'id, T, C, Ep>,
    init: B,
    mut visitor: V,
    token: &mut GhostToken<'id>,
) -> B
where
    V: MoveVisitor<'id, B>,
{
    struct Snapshot {
        occ: Bitboard,
        empty: Bitboard,
        us_bb: Bitboard,
        them_bb: Bitboard,
        us: [Bitboard; 6],
        enemy: [Bitboard; 6],
        king_sq: Square,
        checkers: Bitboard,
        /// Pin lines along ranks and files, and along diagonals.
        pin_hv: Bitboard,
        pin_d12: Bitboard,
        /// Both; only our pinned pieces matter in it.
        blockers: Bitboard,
        ep_capture: EpCaptureSquare,
    }

    let us = T::COLOR;

    // Read the board's Copy state once. GhostCell gives single-owner access, so
    // we can't hold `&Board` while the visitor below takes the token mutably;
    // this copies ~a dozen `u64` bitboards, not the board itself.
    let s = {
        let board = &pos.board.borrow(token).0;
        let occ = board.occupancy();
        let us_pieces = board.pieces[us.index()];
        let enemy = board.pieces[(!us).index()];

        // SAFETY: a `Pos` only exists for a `LegalBoard`, which has exactly one
        // king per side, and legal moves never capture a king.
        let king_sq = unsafe { us_pieces[5].lsb().unwrap_unchecked() };
        // Enemy sliders on the king's lines of an empty board: the only ones that
        // can check or pin. Usually there are none, and then the two slider
        // lookups for checks are skipped. No king term: `LegalBoard` rules out
        // adjacent kings, and legal moves never create them.
        let rook_lines = rook::lookup_attacks_0_occ(king_sq) & (enemy[3] | enemy[4]);
        let bishop_lines = bishop::lookup_attacks_0_occ(king_sq) & (enemy[2] | enemy[4]);
        let mut checkers = (knight::lookup_attacks(king_sq) & enemy[1]) | (pawn::lookup_attacks(king_sq, us) & enemy[0]);
        if !rook_lines.is_empty() {
            checkers |= rook::Rook::lookup_attacks(king_sq, occ) & rook_lines;
        }
        if !bishop_lines.is_empty() {
            checkers |= bishop::Bishop::lookup_attacks(king_sq, occ) & bishop_lines;
        }

        // Pins, one mask per kind of line: each holds the squares between a
        // pinner and the king plus the pinner itself, i.e. where a piece
        // pinned on that line may still go. Knowing the kind of line lets a
        // piece that can't move along it (a rook on a diagonal, a pushing
        // pawn on a rank) be ruled out with one mask.
        let pin_line = |lines: Bitboard| {
            let mut pins = Bitboard::empty();
            for x in lines {
                let between = Bitboard::between(x, king_sq);
                if (occ & between).pop_cnt() == 1 {
                    pins |= between | Bitboard::from(x);
                }
            }
            pins
        };
        let pin_hv = pin_line(rook_lines);
        let pin_d12 = pin_line(bishop_lines);

        Snapshot {
            occ,
            empty: !occ,
            us_bb: board.colors[us.index()],
            them_bb: board.colors[(!us).index()],
            us: us_pieces,
            enemy,
            king_sq,
            checkers,
            pin_hv,
            pin_d12,
            blockers: pin_hv | pin_d12,
            ep_capture: board.ep_square,
        }
    };

    let n_checkers = s.checkers.pop_cnt();

    // Check-resolution target masks: which squares may a quiet/capture move land on.
    let (quiet_mask, capture_mask) = match n_checkers {
        0 => (s.empty, s.them_bb),
        1 => {
            // SAFETY: this arm is `n_checkers == 1`.
            let checker = unsafe { s.checkers.lsb().unwrap_unchecked() };
            (Bitboard::between(s.king_sq, checker), s.checkers)
        }
        _ => (Bitboard::empty(), Bitboard::empty()),
    };

    let mut acc = init;
    let step = pawn_utils::single_step(us);
    let promo_bb = Bitboard::from(pawn_utils::promo_rank(us));
    let start_bb = Bitboard::from(pawn_utils::start_rank(us));

    // Enemy home rook squares: capturing a rook here forfeits that side's
    // castling right, which the dedicated capture flags encode at compile time.
    let them_rank = castling_utils::castling_rank(!us);
    let rook_q_bb = Bitboard::from(Square::from((files::A, them_rank)));
    let rook_k_bb = Bitboard::from(Square::from((files::H, them_rank)));

    macro_rules! emit {
        ($flag:ty, $from:expr, $to:expr) => {
            acc = visitor.invoke(
                acc,
                MoveValue::<$flag> {
                    from: $from,
                    to: $to,
                    _flag: PhantomData,
                },
                token,
            );
        };
    }

    // Emit one move (`$per` moves, for promotions) per square of `$set`, or
    // for a BULK visitor add them all with one popcount.
    macro_rules! for_each_or_count {
        ($set:expr, $per:expr, $to:ident => $body:block) => {{
            let set = $set;
            if V::BULK {
                acc = visitor.add_count(acc, set.pop_cnt() * $per);
            } else {
                for $to in set $body
            }
        }};
    }

    // Emit captures by a `$piece`, routing home-rook captures to their
    // dedicated flags. `$wrap` wraps every flag, for the moves of a king or
    // home rook.
    macro_rules! emit_captures {
        ($piece:ident, $from:expr, $captures:expr) => {
            emit_captures!(@flags $from, $captures,
                move_flags::Capture<move_flags::$piece>,
                move_flags::CaptureRookQueenside<move_flags::$piece>,
                move_flags::CaptureRookKingside<move_flags::$piece>)
        };
        ($piece:ident, $from:expr, $captures:expr, $wrap:ident) => {
            emit_captures!(@flags $from, $captures,
                move_flags::$wrap<move_flags::Capture<move_flags::$piece>>,
                move_flags::$wrap<move_flags::CaptureRookQueenside<move_flags::$piece>>,
                move_flags::$wrap<move_flags::CaptureRookKingside<move_flags::$piece>>)
        };
        (@flags $from:expr, $captures:expr, $cap:ty, $cap_q:ty, $cap_k:ty) => {{
            let caps = $captures;
            if V::BULK {
                acc = visitor.add_count(acc, caps.pop_cnt());
            } else {
                let q = caps & rook_q_bb;
                let k = caps & rook_k_bb;
                let plain = caps & !(rook_q_bb | rook_k_bb);
                for t in plain {
                    emit!($cap, $from, t);
                }
                for t in q {
                    emit!($cap_q, $from, t);
                }
                for t in k {
                    emit!($cap_k, $from, t);
                }
            }
        }};
    }

    // The four promotion captures, routing the capture of a home rook to flags
    // that drop the opponent's right from `C`.
    macro_rules! emit_capture_promos {
        ($from:expr, $to:expr) => {{
            let (from, to) = ($from, $to);
            if !(Bitboard::from(to) & rook_q_bb).is_empty() {
                emit_capture_promos!(@four from, to, TakesRookQ);
            } else if !(Bitboard::from(to) & rook_k_bb).is_empty() {
                emit_capture_promos!(@four from, to, TakesRookK);
            } else {
                emit!(move_flags::CapturePromotion<move_flags::Knight>, from, to);
                emit!(move_flags::CapturePromotion<move_flags::Bishop>, from, to);
                emit!(move_flags::CapturePromotion<move_flags::Rook>, from, to);
                emit!(move_flags::CapturePromotion<move_flags::Queen>, from, to);
            }
        }};
        (@four $from:expr, $to:expr, $wrap:ident) => {
            emit!(move_flags::$wrap<move_flags::CapturePromotion<move_flags::Knight>>, $from, $to);
            emit!(move_flags::$wrap<move_flags::CapturePromotion<move_flags::Bishop>>, $from, $to);
            emit!(move_flags::$wrap<move_flags::CapturePromotion<move_flags::Rook>>, $from, $to);
            emit!(move_flags::$wrap<move_flags::CapturePromotion<move_flags::Queen>>, $from, $to);
        };
    }

    // Non-king pieces (no moves resolve a double check).
    if n_checkers <= 1 {
        // Knights. A pinned knight can never move, so only unpinned ones are
        // looped over, with no pin test per knight.
        let knights = s.us[1] & !s.blockers;
        for from in knights {
            let targets = knight::lookup_attacks(from);

            let quiets = targets & quiet_mask;
            for_each_or_count!(quiets, 1, to => {
                emit!(move_flags::Quiet<move_flags::Knight>, from, to);
            });

            emit_captures!(Knight, from, targets & capture_mask);
        }

        // Sliders. Rooks, bishops and queens get their own loops, so every
        // move's flag names its piece. Each runs in two sets, unpinned and
        // pinned, so only the (rare) pinned ones pay for the pin ray.
        // `$attacks` and `$mask` give a piece's attacked and allowed squares.
        macro_rules! slider_moves {
            ($from_set:expr, $attacks:expr, $mask:expr, $piece:ident, $quiet:ty $(, $wrap:ident)?) => {
                for from in $from_set {
                    let targets = $attacks(from) & $mask(from);

                    let quiets = targets & quiet_mask;
                    for_each_or_count!(quiets, 1, to => {
                        emit!($quiet, from, to);
                    });

                    emit_captures!($piece, from, targets & capture_mask $(, $wrap)?);
                }
            };
        }
        let rook_attacks = |from| rook::Rook::lookup_attacks(from, s.occ);
        let bishop_attacks = |from| bishop::Bishop::lookup_attacks(from, s.occ);
        let queen_attacks = |from| rook_attacks(from) | bishop_attacks(from);
        // A pinned slider can only move along its pin line, and only if it
        // moves that way at all: a rook pinned on a diagonal can't move. A
        // line's pin mask is the rest of that line (no other pin line of the
        // same kind crosses it), so it is the pinned slider's whole move mask.
        let unpinned = |_| Bitboard::full();
        let on_pin_hv = |_| s.pin_hv;
        let on_pin_d12 = |_| s.pin_d12;

        // With `C` exact, a right in `C` means its rook still stands on its home
        // square, and that rook's moves drop the right. Both sets are compile-time
        // empty when `C` has no right for us, and for a BULK visitor, which only
        // counts and so keeps the single loop.
        let own_rank = castling_utils::castling_rank(us);
        let home_rook_k = if !V::BULK && C::has_k::<T>() {
            Bitboard::from(Square::from((files::H, own_rank)))
        } else {
            Bitboard::empty()
        };
        let home_rook_q = if !V::BULK && C::has_q::<T>() {
            Bitboard::from(Square::from((files::A, own_rank)))
        } else {
            Bitboard::empty()
        };
        debug_assert!((s.us[pt::ROOK] & (home_rook_k | home_rook_q)) == (home_rook_k | home_rook_q));
        // A home rook is never pinned: with the right, the king stands on e1/e8,
        // and a pinner would have to stand beyond the corner.
        debug_assert!(((home_rook_k | home_rook_q) & s.blockers).is_empty());
        let rooks = s.us[pt::ROOK] & !(home_rook_k | home_rook_q);
        slider_moves!(rooks & !s.blockers, rook_attacks, unpinned, Rook, move_flags::Quiet<move_flags::Rook>);
        slider_moves!(rooks & s.pin_hv, rook_attacks, on_pin_hv, Rook, move_flags::Quiet<move_flags::Rook>);
        slider_moves!(
            home_rook_k,
            rook_attacks,
            unpinned,
            Rook,
            move_flags::RookLeavesK<move_flags::Quiet<move_flags::Rook>>,
            RookLeavesK
        );
        slider_moves!(
            home_rook_q,
            rook_attacks,
            unpinned,
            Rook,
            move_flags::RookLeavesQ<move_flags::Quiet<move_flags::Rook>>,
            RookLeavesQ
        );

        let bishops = s.us[pt::BISHOP];
        slider_moves!(
            bishops & !s.blockers,
            bishop_attacks,
            unpinned,
            Bishop,
            move_flags::Quiet<move_flags::Bishop>
        );
        slider_moves!(
            bishops & s.pin_d12,
            bishop_attacks,
            on_pin_d12,
            Bishop,
            move_flags::Quiet<move_flags::Bishop>
        );

        // A pinned queen moves like a rook along a rank or file pin and like a
        // bishop along a diagonal one; its other attacks could cross the other
        // kind of pin line, so they're left out.
        let queens = s.us[pt::QUEEN];
        slider_moves!(queens & !s.blockers, queen_attacks, unpinned, Queen, move_flags::Quiet<move_flags::Queen>);
        slider_moves!(queens & s.pin_hv, rook_attacks, on_pin_hv, Queen, move_flags::Quiet<move_flags::Queen>);
        slider_moves!(
            queens & s.pin_d12,
            bishop_attacks,
            on_pin_d12,
            Queen,
            move_flags::Quiet<move_flags::Queen>
        );

        // Pawns, all at once with shifts. A pawn pinned on a diagonal can't
        // push, and one pinned on a rank or file can't capture; a pinned pawn
        // that moves must stay on its pin line. No per-pawn loop.
        let pawns = s.us[pt::PAWN];
        let a_file = Bitboard::from(files::A);
        let h_file = Bitboard::from(files::H);
        let west = pawn_utils::capture(us, compass_rose::WEST);
        let east = pawn_utils::capture(us, compass_rose::EAST);
        let dstep = pawn_utils::double_step(us);
        let last_rank = pawn_utils::forward(promo_bb, step);

        // Emit one move per destination square, deriving `from` by shifting
        // `to` back along `dir`.
        macro_rules! emit_shift {
            ($flag:ty, $to_bb:expr, $dir:expr) => {
                for_each_or_count!($to_bb, 1, to => {
                    // SAFETY: `to` is a shift of an on-board pawn by `$dir`.
                    let from = unsafe { offset(to, $dir.neg()) };
                    emit!($flag, from, to);
                });
            };
        }

        // All pawn moves for the pin masks `$pin_hv` and `$pin_d12`. It's expanded
        // twice below, once with the real masks and once with constant empty
        // ones, so the pin handling costs nothing when no pawn is pinned (the
        // usual case), and that's decided once per node.
        macro_rules! pawn_moves {
            ($pin_hv:expr, $pin_d12:expr) => {{
                let (pin_hv, pin_d12): (Bitboard, Bitboard) = ($pin_hv, $pin_d12);

                // Squares a pawn reaches by moving `dir` from `from_set`, keeping
                // the pawns pinned on that kind of line (`pins`) on it.
                let pawn_targets = |from_set: Bitboard, dir, pins: Bitboard| {
                    pawn_utils::forward(from_set & !pins, dir) | (pawn_utils::forward(from_set & pins, dir) & pins)
                };

                // Pushes. The single-push squares are needed before the check
                // mask applies, since a double push only needs the middle square
                // empty.
                let single = pawn_targets(pawns & !pin_d12, step, pin_hv) & s.empty;
                let double = pawn_utils::forward(single & pawn_utils::forward(start_bb, step), step) & s.empty & quiet_mask;
                let single = single & quiet_mask;
                emit_shift!(move_flags::Quiet<move_flags::Pawn>, single & !last_rank, step);
                emit_shift!(move_flags::DoublePawnPush, double, dstep);
                for_each_or_count!(single & last_rank, 4, to => {
                    // SAFETY: `to` is a shift of an on-board pawn by `step`.
                    let from = unsafe { offset(to, step.neg()) };
                    emit!(move_flags::Promotion<move_flags::Knight>, from, to);
                    emit!(move_flags::Promotion<move_flags::Bishop>, from, to);
                    emit!(move_flags::Promotion<move_flags::Rook>, from, to);
                    emit!(move_flags::Promotion<move_flags::Queen>, from, to);
                });

                // Captures, guarding against file wrap.
                let capturers = pawns & !pin_hv;
                macro_rules! pawn_captures {
                    ($dir:expr, $edge:expr) => {{
                        let targets = pawn_targets(capturers & !$edge, $dir, pin_d12) & capture_mask;
                        emit_shift!(move_flags::Capture<move_flags::Pawn>, targets & !last_rank, $dir);
                        for_each_or_count!(targets & last_rank, 4, to => {
                            // SAFETY: `to` is a shift of an on-board pawn by `$dir`.
                            let from = unsafe { offset(to, $dir.neg()) };
                            emit_capture_promos!(from, to);
                        });
                    }};
                }
                pawn_captures!(west, a_file);
                pawn_captures!(east, h_file);
            }};
        }
        if (pawns & s.blockers).is_empty() {
            pawn_moves!(Bitboard::empty(), Bitboard::empty());
        } else {
            pawn_moves!(s.pin_hv, s.pin_d12);
        }

        // En passant (pinned or not: the legality simulation below also covers
        // the pin case by exposing the king). `cap` is the captured pawn's
        // square; `tgt` is where our pawn lands.
        // `Ep::AVAILABLE` is a compile-time constant, so this whole block is
        // eliminated when the position has no en-passant square.
        if Ep::AVAILABLE {
            // SAFETY: we only enter this path if Ep is AVAILABLE.
            let cap = unsafe { s.ep_capture.v().unwrap_unchecked() };
            let tgt_bb = pawn_utils::forward(Bitboard::from(cap), step);
            // SAFETY: `cap` is on rank 4 or 5 (checked by `LegalBoard::parse`),
            // so one step forward stays on the board.
            let tgt = unsafe { offset(cap, step) };
            let ep_from = pawn_utils::backward(pawn_utils::forward(pawns & !a_file, west) & tgt_bb, west)
                | pawn_utils::backward(pawn_utils::forward(pawns & !h_file, east) & tgt_bb, east);
            for from in ep_from {
                // The king must not be exposed once both pawns have moved off
                // their squares (a pin along the rank, through both of them).
                let legal = {
                    let occ_after = (s.occ & !(Bitboard::from(from) | Bitboard::from(cap))) | tgt_bb;
                    let mut enemy_after = s.enemy;
                    enemy_after[pt::PAWN] &= !Bitboard::from(cap);
                    attackers_to(s.king_sq, occ_after, !us, &enemy_after).is_empty()
                };
                if legal {
                    emit!(move_flags::EnPassant, from, tgt);
                }
            }
        }
    }

    // Castling rights live only in the type-level `C`, and it is exact: king
    // moves, home-rook moves and captures of a home rook all carry flags that
    // drop the right. So the castling gate is a compile-time constant, and a
    // right in `C` implies king and rook on their home squares
    // (`LegalBoard::parse` checks that at the root).
    let rank = castling_utils::castling_rank(us);
    let home_king = Square::from((files::E, rank));
    let f = Square::from((files::F, rank));
    let g = Square::from((files::G, rank));
    let d = Square::from((files::D, rank));
    let c = Square::from((files::C, rank));
    let b = Square::from((files::B, rank));

    // King moves and castling. Nothing is tested when the king has no square
    // to go to: usually it's boxed in by its own pieces, and then there are no
    // king moves and no castles either (castling needs f1/d1 empty, and those
    // are king targets). With one target, that square is tested on its own;
    // with more, one enemy attack map is cheaper than a test per square.
    let king_targets = king::lookup_attacks(s.king_sq) & !s.us_bb;
    if !king_targets.is_empty() {
        let occ_no_king = s.occ & !Bitboard::from(s.king_sq);
        let use_map = king_targets.pop_cnt() > KING_TARGETS_TESTED_ONE_BY_ONE;
        // Every square the enemy attacks, with our king lifted off the board so
        // sliders see through it.
        let danger = if !use_map {
            Bitboard::empty()
        } else {
            let e = &s.enemy;
            let them = !us;
            let mut d = pawn_utils::forward(e[0] & !Bitboard::from(files::A), pawn_utils::capture(them, compass_rose::WEST))
                | pawn_utils::forward(e[0] & !Bitboard::from(files::H), pawn_utils::capture(them, compass_rose::EAST));
            for sq in e[5] {
                d |= king::lookup_attacks(sq);
            }
            for sq in e[1] {
                d |= knight::lookup_attacks(sq);
            }
            for sq in e[2] | e[4] {
                d |= bishop::Bishop::lookup_attacks(sq, occ_no_king);
            }
            for sq in e[3] | e[4] {
                d |= rook::Rook::lookup_attacks(sq, occ_no_king);
            }
            d
        };

        let attacked = |sq: Square| {
            if use_map {
                !(danger & Bitboard::from(sq)).is_empty()
            } else {
                !attackers_to(sq, occ_no_king, !us, &s.enemy).is_empty()
            }
        };
        let safe = if use_map {
            king_targets & !danger
        } else {
            let mut safe = Bitboard::empty();
            for to in king_targets {
                if !attacked(to) {
                    safe |= Bitboard::from(to);
                }
            }
            safe
        };
        for_each_or_count!(safe & s.empty, 1, to => {
            emit!(move_flags::KingMove<move_flags::Quiet<move_flags::King>>, s.king_sq, to);
        });
        emit_captures!(King, s.king_sq, safe & s.them_bb, KingMove);

        if C::has_k::<T>() && n_checkers == 0 {
            // f is a king target whenever the path is empty, so `safe` has it.
            let path = Bitboard::from(f) | Bitboard::from(g);
            if (path & s.occ).is_empty() && !(safe & Bitboard::from(f)).is_empty() && !attacked(g) {
                debug_assert!(s.king_sq == home_king && !(s.us[3] & Bitboard::from(Square::from((files::H, rank)))).is_empty());
                emit!(move_flags::KingCastle, s.king_sq, g);
            }
        }
        if C::has_q::<T>() && n_checkers == 0 {
            let path = Bitboard::from(d) | Bitboard::from(c) | Bitboard::from(b);
            if (path & s.occ).is_empty() && !(safe & Bitboard::from(d)).is_empty() && !attacked(c) {
                debug_assert!(s.king_sq == home_king && !(s.us[3] & Bitboard::from(Square::from((files::A, rank)))).is_empty());
                emit!(move_flags::QueenCastle, s.king_sq, c);
            }
        }
    }

    acc
}

/// Runtime side to move.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RtSide {
    White,
    Black,
}

impl RtSide {
    const fn color(self) -> Color {
        match self {
            RtSide::White => colors::WHITE,
            RtSide::Black => colors::BLACK,
        }
    }
}

const impl From<RtTurn> for RtSide {
    fn from(turn: RtTurn) -> Self {
        if turn == colors::WHITE { RtSide::White } else { RtSide::Black }
    }
}

/// Parse a FEN into nephrid's piece placement, the en-passant capture square,
/// the side to move and the castling rights. Syntax only; `LegalBoard::parse`
/// adds the checks move generation relies on.
fn parse_fen(fen: &str) -> Result<(PieceInfo, EpCaptureSquare, RtSide, RtCastling), FenParseError> {
    let FenParts {
        pieces,
        turn,
        castling,
        ep_target,
        ..
    } = FenImport(&mut Tokenizer::new(fen)).parts()?;
    Ok((pieces, EpCaptureSquare::from((ep_target, !turn)), RtSide::from(turn), castling))
}

macro_rules! perft_fen_dispatch {
    ($f:ident, $cell:expr, $token:expr, $depth:expr, $side:expr, $castling:expr, $ep:ty $(, $arg:expr)?) => {
        perft_fen_dispatch!(@arm $f, $cell, $token, $depth, $side, $castling, $ep, [$($arg)?];
            (_0000, 0b0000), (_0001, 0b0001), (_0010, 0b0010), (_0011, 0b0011),
            (_0100, 0b0100), (_0101, 0b0101), (_0110, 0b0110), (_0111, 0b0111),
            (_1000, 0b1000), (_1001, 0b1001), (_1010, 0b1010), (_1011, 0b1011),
            (_1100, 0b1100), (_1101, 0b1101), (_1110, 0b1110), (_1111, 0b1111))
    };
    (@arm $f:ident, $cell:expr, $token:expr, $depth:expr, $side:expr, $castling:expr, $ep:ty, $args:tt; $(($st:ident, $mask:literal)),* $(,)?) => {{
        match ($side, $castling) {
            $(
                (RtSide::White, $mask) => perft_fen_dispatch!(@call $f, Pos::<turns::White, castling::$st, $ep>::new($cell), $token, $depth, $args),
                (RtSide::Black, $mask) => perft_fen_dispatch!(@call $f, Pos::<turns::Black, castling::$st, $ep>::new($cell), $token, $depth, $args),
            )*
            _ => unreachable!("invalid castling mask"),
        }
    }};
    (@call $f:ident, $pos:expr, $token:expr, $depth:expr, [$($arg:expr)?]) => {
        $f($pos, $token, $depth $(, $arg)?)
    };
}

/// Runs `$f(pos, token, depth[, arg])` on the position `$fen` describes, with
/// its type-level state picked from the FEN.
macro_rules! run_on_fen {
    ($f:ident, $fen:expr, $depth:expr $(, $arg:expr)?) => {{
        let (board, side, castling) = LegalBoard::parse($fen).expect("Invalid FEN");
        let castling = castling.v();
        let has_ep = board.0.ep_square.is_some();
        GhostToken::new(|mut token| {
            let cell = GhostCell::new(board);
            if has_ep {
                perft_fen_dispatch!($f, &cell, &mut token, $depth, side, castling, ep_squares::Some $(, $arg)?)
            } else {
                perft_fen_dispatch!($f, &cell, &mut token, $depth, side, castling, ep_squares::None $(, $arg)?)
            }
        })
    }};
}

/// Run perft from an arbitrary FEN string.
pub fn perft_fen(fen: &str, depth: u8) -> u64 {
    run_on_fen!(perft, fen, depth)
}

/// Perft from a FEN, split by root move: hands each legal move and its node
/// count to `visitor`, in generation order, and returns the total.
pub fn perft_divide_fen(fen: &str, depth: u8, visitor: &mut impl DivideVisitor) -> u64 {
    run_on_fen!(divide, fen, depth, visitor)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn to_fen_round_trips() {
        for fen in [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R b KQkq - 0 1",
            "rnbqkbnr/pppp1ppp/8/8/4Pp2/8/PPPP2PP/RNBQKBNR b KQkq e3 0 1",
        ] {
            let (pieces, ep_square, side, castling) = parse_fen(fen).unwrap();
            let board = Board::from_piece_info(&pieces, ep_square);
            let turn = if side == RtSide::White { colors::WHITE } else { colors::BLACK };
            assert_eq!(board.to_fen(turn, castling), fen);
        }
    }

    #[test]
    fn legal_board_round_trips() {
        for fen in [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
            "r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1",
            "rnbqkbnr/pppp1ppp/8/8/4Pp2/8/PPPP2PP/RNBQKBNR b KQkq e3 0 1",
            "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1",
        ] {
            let (board, side, castling) = LegalBoard::parse(fen).unwrap();
            assert_eq!(board.0.to_fen(side.color(), castling), fen);
        }
    }

    #[test]
    fn legal_board_rejects_broken_positions() {
        let err = |fen| LegalBoard::parse(fen).err().unwrap_or_else(|| panic!("accepted {fen}"));

        assert!(matches!(
            err("4k3/8/8/8/8/8/8/8 w - - 0 1"),
            PositionError::KingCount {
                side: RtSide::White,
                count: 0
            }
        ));
        assert!(matches!(
            err("4k2k/8/8/8/8/8/8/4K3 w - - 0 1"),
            PositionError::KingCount {
                side: RtSide::Black,
                count: 2
            }
        ));
        // White to move while the black king stands in the e-file rook's line.
        assert!(matches!(err("4k3/8/8/8/8/8/8/4RK2 w - - 0 1"), PositionError::OpponentInCheck));
        assert!(matches!(err("P3k3/8/8/8/8/8/8/4K3 w - - 0 1"), PositionError::PawnOnBackRank(_)));
        // Right without the rook, and right with the king off e1.
        assert!(matches!(
            err("4k3/8/8/8/8/8/8/4K3 w K - 0 1"),
            PositionError::CastlingWithoutPieces { side: RtSide::White, .. }
        ));
        assert!(matches!(
            err("4k3/8/8/8/8/8/8/3K3R w K - 0 1"),
            PositionError::CastlingWithoutPieces { side: RtSide::White, .. }
        ));
        // No pawn behind d6, and a pawn that couldn't have passed d7.
        assert!(matches!(err("4k3/8/8/8/8/8/8/4K3 w - d6 0 1"), PositionError::InvalidEpSquare(_)));
        assert!(matches!(err("4k3/3p4/8/3pP3/8/8/8/4K3 w - d6 0 1"), PositionError::InvalidEpSquare(_)));
    }

    fn assert_perft(fen: &str, depth: u8, expected: u64) {
        assert_eq!(perft_fen(fen, depth), expected, "perft({depth}) mismatch for {fen}");
    }

    /// The root moves in UCI notation with their node counts, and the total.
    fn divide_collect(fen: &str, depth: u8) -> (Vec<(String, u64)>, u64) {
        struct Collect(Vec<(String, u64)>);
        impl DivideVisitor for Collect {
            fn visit<M: UciMove>(&mut self, m: &M, nodes: u64) {
                self.0.push((m.uci().to_string(), nodes));
            }
        }
        let mut splits = Collect(Vec::new());
        let total = perft_divide_fen(fen, depth, &mut splits);
        (splits.0, total)
    }

    #[test]
    fn divide_sums_to_perft() {
        for fen in [
            "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
            "r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1",
            "8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1",
            "rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8",
            "4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1",
        ] {
            let (splits, total) = divide_collect(fen, 3);
            assert_eq!(total, perft_fen(fen, 3), "{fen}");
            assert_eq!(splits.iter().map(|(_, n)| n).sum::<u64>(), total, "{fen}");
            assert_eq!(splits.len() as u64, perft_fen(fen, 1), "{fen}");
        }
    }

    #[test]
    fn divide_prints_uci_moves() {
        let (kiwipete, _) = divide_collect("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", 1);
        let (pos5, _) = divide_collect("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", 1);
        let (ep, _) = divide_collect("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", 1);
        let has = |splits: &[(String, u64)], mv: &str| splits.iter().any(|(m, _)| m == mv);
        // Castling as the king's move; promotions with the piece letter.
        for mv in ["e1g1", "e1c1", "e2a6"] {
            assert!(has(&kiwipete, mv), "{mv} missing");
        }
        for mv in ["d7c8q", "d7c8r", "d7c8b", "d7c8n"] {
            assert!(has(&pos5, mv), "{mv} missing");
        }
        assert!(has(&ep, "e5d6"));
        assert_eq!(divide_collect("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", 0), (Vec::new(), 1));
    }

    // The six standard perft positions (same set nephrid uses in
    // `engine/src/core/move_iter/test.rs`), with the canonical node counts.
    #[test]
    fn perft_start_position() {
        assert_perft("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1", 5, 4_865_609);
    }

    #[test]
    fn perft_kiwipete() {
        assert_perft("r3k2r/p1ppqpb1/bn2pnp1/3PN3/1p2P3/2N2Q1p/PPPBBPPP/R3K2R w KQkq - 0 1", 5, 193_690_690);
    }

    #[test]
    fn perft_position_3() {
        assert_perft("8/2p5/3p4/KP5r/1R3p1k/8/4P1P1/8 w - - 0 1", 6, 11_030_083);
    }

    #[test]
    fn perft_position_4() {
        assert_perft("r3k2r/Pppp1ppp/1b3nbN/nP6/BBP1P3/q4N2/Pp1P2PP/R2Q1RK1 w kq - 0 1", 5, 15_833_292);
    }

    #[test]
    fn perft_position_5() {
        assert_perft("rnbq1k1r/pp1Pbppp/2p5/8/2B5/8/PPP1NnPP/RNBQK2R w KQ - 1 8", 5, 89_941_194);
    }

    #[test]
    fn perft_position_6() {
        assert_perft("r4rk1/1pp1qppp/p1np1n2/2b1p1B1/2B1P1b1/P1NP1N2/1PP1QPPP/R4RK1 w - - 0 10", 5, 164_075_551);
    }

    // Position with an en-passant square in the FEN, so the `perft_fen` dispatch
    // selects `ep_squares::Some` (rather than the default `None`).
    #[test]
    fn perft_ep_initial() {
        assert_perft("4k3/8/8/3pP3/8/8/8/4K3 w - d6 0 1", 3, 276);
    }
}
