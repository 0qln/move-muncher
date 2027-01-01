#![allow(unused_labels)]
#![allow(non_camel_case_types)]
#![feature(const_trait_impl)]
#![feature(const_cmp)]
#![feature(const_ops)]
#![feature(const_convert)]

use engine::core::{
    bitboard::Bitboard,
    castling::CastlingSide,
    color::{Color, colors},
    coordinates::{CompassRose, EpCaptureSquare, EpTargetSquare, Square, castling as castling_utils, compass_rose, files, pawn_utils},
    move_iter::{bishop, king, knight, pawn, rook, sliding_piece::SlidingAttacks},
    piece::{Piece, piece_type},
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

pub trait Move: Copy {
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

/// The board: piece placement (`PieceInfo`) plus the runtime en-passant square.
/// Turn, castling rights and en-passant availability live in the type
/// parameters of `Pos`; only the en-passant *square* is runtime.
pub struct Board {
    pieces: PieceInfo,
    ep_square: EpCaptureSquare,
}

/// What every move restores: the en-passant square it replaced.
#[derive(Clone, Copy)]
pub struct Undo {
    prev_ep: EpCaptureSquare,
}

/// A capture's undo also holds the captured piece. Only capture flags produce
/// one, so unmake never has to ask whether something was captured. The square
/// follows from the move (`to`, or behind it for en passant) and isn't stored.
#[derive(Clone, Copy)]
pub struct CaptureUndo {
    base: Undo,
    captured: Piece,
}

impl Board {
    fn move_piece(&mut self, from: Square, to: Square) {
        self.pieces.move_piece(from, to, &mut ());
    }
    fn remove_piece(&mut self, sq: Square) -> Piece {
        self.pieces.remove_piece(sq, &mut ())
    }
    fn put_piece(&mut self, sq: Square, piece: Piece) {
        self.pieces.put_piece(sq, piece, &mut ());
    }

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
    pub fn to_fen(&self, turn: RtTurn, castling: RtCastling) -> String {
        FenExport(&BoardFen(self, turn, castling)).to_string()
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
        let (board, side, castling) = parse_fen(fen)?;
        let us = side.color();
        let them = !us;
        let pieces = &board.pieces;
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
            && !attackers_to(their_king, occ, us, &piece_array(pieces, us)).is_empty()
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
        if let Some(cap) = board.ep_square.v() {
            let cap_bb = Bitboard::from(cap);
            let push_rank = pawn_utils::forward(Bitboard::from(pawn_utils::start_rank(them)), pawn_utils::double_step(them));
            let passed = pawn_utils::backward(cap_bb, pawn_utils::single_step(them)) | pawn_utils::backward(cap_bb, pawn_utils::double_step(them));
            let is_their_pawn = !(pieces.get_bitboard(piece_type::PAWN, them) & cap_bb).is_empty();
            if (push_rank & cap_bb).is_empty() || !is_their_pawn || !(passed & occ).is_empty() {
                return Err(PositionError::InvalidEpSquare(cap));
            }
        }

        Ok((LegalBoard(board), side, castling))
    }
}

/// Adapter giving `Board` + the type-level turn the shape `FenExport` wants.
struct BoardFen<'a>(&'a Board, RtTurn, RtCastling);

impl FenSource for BoardFen<'_> {
    fn pieces(&self) -> &PieceInfo {
        &self.0.pieces
    }
    fn turn(&self) -> RtTurn {
        self.1
    }
    fn castling(&self) -> RtCastling {
        self.2
    }
    // the stored color is that of the pawn being captured, i.e. the side not to move
    fn ep_target(&self) -> EpTargetSquare {
        EpTargetSquare::from((self.0.ep_square, !self.1))
    }
}

impl Default for Board {
    fn default() -> Self {
        Board {
            pieces: PieceInfo::default(),
            ep_square: EpCaptureSquare::none(),
        }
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

    fn make(board: &mut Board, from: Square, to: Square, us: Color) -> Self::Undo;
    fn unmake(board: &mut Board, from: Square, to: Square, us: Color, undo: Self::Undo);
}

mod move_flags {
    use super::*;

    pub struct Quiet;
    pub struct DoublePawnPush;
    pub struct PromotionKnight;
    pub struct PromotionBishop;
    pub struct PromotionRook;
    pub struct PromotionQueen;
    pub struct CapturePromotionKnight;
    pub struct CapturePromotionBishop;
    pub struct CapturePromotionRook;
    pub struct CapturePromotionQueen;
    pub struct KingCastle;
    pub struct QueenCastle;
    pub struct Capture;
    pub struct CaptureRookQueenside;
    pub struct CaptureRookKingside;
    pub struct EnPassant;

    impl MoveFlag for Quiet {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::None;
        type Undo = Undo;
        fn make(board: &mut Board, from: Square, to: Square, _us: Color) -> Undo {
            let undo = board.begin_move();
            board.move_piece(from, to);
            undo
        }
        fn unmake(board: &mut Board, from: Square, to: Square, _us: Color, undo: Undo) {
            board.move_piece(to, from);
            board.end_move(undo);
        }
    }

    impl MoveFlag for DoublePawnPush {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::Some;
        type Undo = Undo;
        fn make(board: &mut Board, from: Square, to: Square, _us: Color) -> Undo {
            let undo = board.begin_move();
            board.move_piece(from, to);
            // SAFETY: if the input move is a double pawn push, this is correct. The
            // capture square is the doubled pawn's destination square.
            board.ep_square = unsafe { EpCaptureSquare::some(to) };
            undo
        }
        fn unmake(board: &mut Board, from: Square, to: Square, _us: Color, undo: Undo) {
            board.move_piece(to, from);
            board.end_move(undo);
        }
    }

    impl MoveFlag for Capture {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::None;
        type Undo = CaptureUndo;
        fn make(board: &mut Board, from: Square, to: Square, _us: Color) -> CaptureUndo {
            let captured = board.remove_piece(to);
            let base = board.begin_move();
            board.move_piece(from, to);
            CaptureUndo { base, captured }
        }
        fn unmake(board: &mut Board, from: Square, to: Square, _us: Color, undo: CaptureUndo) {
            board.move_piece(to, from);
            board.put_piece(to, undo.captured);
            board.end_move(undo.base);
        }
    }

    impl MoveFlag for CaptureRookQueenside {
        type ApplyCastling<C: Castling, T: Turn> = C::Take_Q<T::Next>;
        type ApplyEp = ep_squares::None;
        type Undo = CaptureUndo;
        fn make(board: &mut Board, from: Square, to: Square, _us: Color) -> CaptureUndo {
            let captured = board.remove_piece(to);
            let base = board.begin_move();
            board.move_piece(from, to);
            CaptureUndo { base, captured }
        }
        fn unmake(board: &mut Board, from: Square, to: Square, _us: Color, undo: CaptureUndo) {
            board.move_piece(to, from);
            board.put_piece(to, undo.captured);
            board.end_move(undo.base);
        }
    }

    impl MoveFlag for CaptureRookKingside {
        type ApplyCastling<C: Castling, T: Turn> = C::Take_K<T::Next>;
        type ApplyEp = ep_squares::None;
        type Undo = CaptureUndo;
        fn make(board: &mut Board, from: Square, to: Square, _us: Color) -> CaptureUndo {
            let captured = board.remove_piece(to);
            let base = board.begin_move();
            board.move_piece(from, to);
            CaptureUndo { base, captured }
        }
        fn unmake(board: &mut Board, from: Square, to: Square, _us: Color, undo: CaptureUndo) {
            board.move_piece(to, from);
            board.put_piece(to, undo.captured);
            board.end_move(undo.base);
        }
    }

    impl MoveFlag for EnPassant {
        type ApplyCastling<C: Castling, T: Turn> = C;
        type ApplyEp = ep_squares::None;
        type Undo = CaptureUndo;
        fn make(board: &mut Board, from: Square, to: Square, us: Color) -> CaptureUndo {
            let captured = board.remove_piece(ep_capture_square(to, us));
            let base = board.begin_move();
            board.move_piece(from, to);
            CaptureUndo { base, captured }
        }
        fn unmake(board: &mut Board, from: Square, to: Square, us: Color, undo: CaptureUndo) {
            board.move_piece(to, from);
            board.put_piece(ep_capture_square(to, us), undo.captured);
            board.end_move(undo.base);
        }
    }

    macro_rules! impl_promo {
        ($flag:ident, $pt:path) => {
            impl MoveFlag for $flag {
                type ApplyCastling<C: Castling, T: Turn> = C;
                type ApplyEp = ep_squares::None;
                type Undo = Undo;
                fn make(board: &mut Board, from: Square, to: Square, us: Color) -> Undo {
                    let undo = board.begin_move();
                    board.remove_piece(from);
                    board.put_piece(to, Piece::from((us, $pt)));
                    undo
                }
                fn unmake(board: &mut Board, from: Square, to: Square, us: Color, undo: Undo) {
                    board.remove_piece(to);
                    board.put_piece(from, Piece::from((us, piece_type::PAWN)));
                    board.end_move(undo);
                }
            }
        };
    }
    impl_promo!(PromotionKnight, piece_type::KNIGHT);
    impl_promo!(PromotionBishop, piece_type::BISHOP);
    impl_promo!(PromotionRook, piece_type::ROOK);
    impl_promo!(PromotionQueen, piece_type::QUEEN);

    macro_rules! impl_capture_promo {
        ($flag:ident, $pt:path) => {
            impl MoveFlag for $flag {
                type ApplyCastling<C: Castling, T: Turn> = C;
                type ApplyEp = ep_squares::None;
                type Undo = CaptureUndo;
                fn make(board: &mut Board, from: Square, to: Square, us: Color) -> CaptureUndo {
                    let captured = board.remove_piece(to);
                    let base = board.begin_move();
                    board.remove_piece(from);
                    board.put_piece(to, Piece::from((us, $pt)));
                    CaptureUndo { base, captured }
                }
                fn unmake(board: &mut Board, from: Square, to: Square, us: Color, undo: CaptureUndo) {
                    board.remove_piece(to);
                    board.put_piece(from, Piece::from((us, piece_type::PAWN)));
                    board.put_piece(to, undo.captured);
                    board.end_move(undo.base);
                }
            }
        };
    }
    impl_capture_promo!(CapturePromotionKnight, piece_type::KNIGHT);
    impl_capture_promo!(CapturePromotionBishop, piece_type::BISHOP);
    impl_capture_promo!(CapturePromotionRook, piece_type::ROOK);
    impl_capture_promo!(CapturePromotionQueen, piece_type::QUEEN);

    impl MoveFlag for KingCastle {
        type ApplyCastling<C: Castling, T: Turn> = <<C as Castling>::Take_K<T> as Castling>::Take_Q<T>;
        type ApplyEp = ep_squares::None;
        type Undo = Undo;
        fn make(board: &mut Board, from: Square, to: Square, us: Color) -> Undo {
            let rank = castling_utils::castling_rank(us);
            let undo = board.begin_move();
            board.move_piece(from, to);
            board.move_piece(Square::from((files::H, rank)), Square::from((files::F, rank)));
            undo
        }
        fn unmake(board: &mut Board, from: Square, to: Square, us: Color, undo: Undo) {
            let rank = castling_utils::castling_rank(us);
            board.move_piece(to, from);
            board.move_piece(Square::from((files::F, rank)), Square::from((files::H, rank)));
            board.end_move(undo);
        }
    }

    impl MoveFlag for QueenCastle {
        type ApplyCastling<C: Castling, T: Turn> = <<C as Castling>::Take_K<T> as Castling>::Take_Q<T>;
        type ApplyEp = ep_squares::None;
        type Undo = Undo;
        fn make(board: &mut Board, from: Square, to: Square, us: Color) -> Undo {
            let rank = castling_utils::castling_rank(us);
            let undo = board.begin_move();
            board.move_piece(from, to);
            board.move_piece(Square::from((files::A, rank)), Square::from((files::D, rank)));
            undo
        }
        fn unmake(board: &mut Board, from: Square, to: Square, us: Color, undo: Undo) {
            let rank = castling_utils::castling_rank(us);
            board.move_piece(to, from);
            board.move_piece(Square::from((files::D, rank)), Square::from((files::A, rank)));
            board.end_move(undo);
        }
    }

    // Wrappers that drop castling rights from the type-level `C` on top of
    // the wrapped flag, so `C` stays exact: a right is in `C` iff its king and
    // rook never left home and the rook wasn't captured. The board update is
    // the wrapped flag's.
    macro_rules! delegate_to_wrapped {
        () => {
            type ApplyEp = F::ApplyEp;
            type Undo = F::Undo;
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

/// Piece bitboards for `color`, in order PAWN, KNIGHT, BISHOP, ROOK, QUEEN, KING.
fn piece_array(pieces: &PieceInfo, color: Color) -> [Bitboard; 6] {
    [
        pieces.get_bitboard(piece_type::PAWN, color),
        pieces.get_bitboard(piece_type::KNIGHT, color),
        pieces.get_bitboard(piece_type::BISHOP, color),
        pieces.get_bitboard(piece_type::ROOK, color),
        pieces.get_bitboard(piece_type::QUEEN, color),
        pieces.get_bitboard(piece_type::KING, color),
    ]
}

/// Pieces of `by` that attack `to`, given the occupancy `occ`.
fn attackers_to(to: Square, occ: Bitboard, by: Color, p: &[Bitboard; 6]) -> Bitboard {
    (rook::Rook::lookup_attacks(to, occ) & (p[3] | p[4]))
        | (bishop::Bishop::lookup_attacks(to, occ) & (p[2] | p[4]))
        | (knight::lookup_attacks(to) & p[1])
        | (king::lookup_attacks(to) & p[5])
        | (pawn::lookup_attacks(to, !by) & p[0])
}

/// If `sq` is pinned against our king, restrict it to the pin ray; otherwise allow
/// everything.
const fn pin_mask(sq: Square, sq_bb: Bitboard, blockers: Bitboard, king_sq: Square) -> Bitboard {
    debug_assert!(sq_bb == Bitboard::from(sq));

    if (Bitboard::from(sq) & blockers).is_empty() {
        Bitboard::full()
    } else {
        Bitboard::ray(sq, king_sq)
    }
}

/// With more king targets than this, `fold_moves` builds one enemy attack map
/// instead of testing each target. Chosen by benchmarking.
const KING_TARGETS_TESTED_ONE_BY_ONE: u32 = 2;

/// The batch pawn generator only pays off once the side to move has at least
/// this many pawns; below it, the per-pawn loop is cheaper (the batch path has a
/// fixed per-node bitboard overhead). Chosen by benchmarking.
const PAWN_BATCH_THRESHOLD: u32 = 4;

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
        blockers: Bitboard,
        ep_capture: EpCaptureSquare,
    }

    let us = T::COLOR;

    // Read the board's Copy state once. GhostCell gives single-owner access, so
    // we can't hold `&Board` while the visitor below takes the token mutably;
    // this copies ~a dozen `u64` bitboards, not the board itself.
    let s = {
        let board = &pos.board.borrow(token).0;
        let occ = board.pieces.get_occupancy();
        let us_pieces = piece_array(&board.pieces, us);
        let enemy = piece_array(&board.pieces, !us);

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

        // X-ray blockers (pinned pieces).
        let x_ray = rook_lines | bishop_lines;
        let mut blockers = Bitboard::empty();
        let mut xb = x_ray;
        while let Some(x) = xb.pop_lsb() {
            let between = Bitboard::between(x, king_sq);
            if (occ & between).pop_cnt() == 1 {
                blockers |= between;
            }
        }

        Snapshot {
            occ,
            empty: !occ,
            us_bb: board.pieces.get_color_bb(us),
            them_bb: board.pieces.get_color_bb(!us),
            us: us_pieces,
            enemy,
            king_sq,
            checkers,
            blockers,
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

    // Emit captures, routing home-rook captures to their dedicated flags.
    // `$wrap` wraps every flag, for the moves of a king or home rook.
    macro_rules! emit_captures {
        ($from:expr, $captures:expr) => {
            emit_captures!(@flags $from, $captures, move_flags::Capture, move_flags::CaptureRookQueenside, move_flags::CaptureRookKingside)
        };
        ($from:expr, $captures:expr, $wrap:ident) => {
            emit_captures!(@flags $from, $captures,
                move_flags::$wrap<move_flags::Capture>,
                move_flags::$wrap<move_flags::CaptureRookQueenside>,
                move_flags::$wrap<move_flags::CaptureRookKingside>)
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
                emit!(move_flags::CapturePromotionKnight, from, to);
                emit!(move_flags::CapturePromotionBishop, from, to);
                emit!(move_flags::CapturePromotionRook, from, to);
                emit!(move_flags::CapturePromotionQueen, from, to);
            }
        }};
        (@four $from:expr, $to:expr, $wrap:ident) => {
            emit!(move_flags::$wrap<move_flags::CapturePromotionKnight>, $from, $to);
            emit!(move_flags::$wrap<move_flags::CapturePromotionBishop>, $from, $to);
            emit!(move_flags::$wrap<move_flags::CapturePromotionRook>, $from, $to);
            emit!(move_flags::$wrap<move_flags::CapturePromotionQueen>, $from, $to);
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
                emit!(move_flags::Quiet, from, to);
            });

            emit_captures!(from, targets & capture_mask);
        }

        // Rook-like sliders (rooks + queens).
        // TODO: deduplicate the pin_mask computation for the queens
        // Sliders are looped over in two sets, unpinned and pinned, so only the
        // (rare) pinned ones pay for the pin ray. `$mask` gives a piece's
        // allowed squares.
        macro_rules! rook_like_moves {
            ($from_set:expr, $mask:expr, $quiet:ty $(, $wrap:ident)?) => {
                for from in $from_set {
                    let targets = rook::Rook::lookup_attacks(from, s.occ) & $mask(from);

                    let quiets = targets & quiet_mask;
                    for_each_or_count!(quiets, 1, to => {
                        emit!($quiet, from, to);
                    });

                    emit_captures!(from, targets & capture_mask $(, $wrap)?);
                }
            };
        }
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
        debug_assert!((s.us[3] & (home_rook_k | home_rook_q)) == (home_rook_k | home_rook_q));
        // A home rook is never pinned: with the right, the king stands on e1/e8,
        // and a pinner would have to stand beyond the corner.
        debug_assert!(((home_rook_k | home_rook_q) & s.blockers).is_empty());
        let unpinned = |_| Bitboard::full();
        let pinned = |from| Bitboard::ray(from, s.king_sq);
        let rook_like = (s.us[3] | s.us[4]) & !(home_rook_k | home_rook_q);
        rook_like_moves!(rook_like & !s.blockers, unpinned, move_flags::Quiet);
        rook_like_moves!(rook_like & s.blockers, pinned, move_flags::Quiet);
        rook_like_moves!(home_rook_k, unpinned, move_flags::RookLeavesK<move_flags::Quiet>, RookLeavesK);
        rook_like_moves!(home_rook_q, unpinned, move_flags::RookLeavesQ<move_flags::Quiet>, RookLeavesQ);

        // Bishop-like sliders (bishops + queens), split the same way.
        macro_rules! bishop_like_moves {
            ($from_set:expr, $mask:expr) => {
                for from in $from_set {
                    let targets = bishop::Bishop::lookup_attacks(from, s.occ) & $mask(from);

                    let quiets = targets & quiet_mask;
                    for_each_or_count!(quiets, 1, to => {
                        emit!(move_flags::Quiet, from, to);
                    });

                    emit_captures!(from, targets & capture_mask);
                }
            };
        }
        let bishop_like = s.us[2] | s.us[4];
        bishop_like_moves!(bishop_like & !s.blockers, unpinned);
        bishop_like_moves!(bishop_like & s.blockers, pinned);

        // Pawns. With enough pawns, bulk-generate the unpinned ones with
        // bitboard shifts; below that the fixed shift overhead isn't worth it
        // and the per-pawn loop is cheaper. En passant is shared (at most two
        // capturers either way).
        let pawns = s.us[0];
        let a_file = Bitboard::from(files::A);
        let h_file = Bitboard::from(files::H);
        let west = pawn_utils::capture(us, compass_rose::WEST);
        let east = pawn_utils::capture(us, compass_rose::EAST);

        if pawns.pop_cnt() >= PAWN_BATCH_THRESHOLD {
            let pinned = pawns & s.blockers;
            let unpinned = pawns & !s.blockers;
            let promo_pawns = pawns & promo_bb;
            let non_promo = pawns & !promo_bb;
            let dstep = pawn_utils::double_step(us);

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

            // Single pushes (non-promoting).
            emit_shift!(move_flags::Quiet, pawn_utils::forward(unpinned & non_promo, step) & quiet_mask, step);

            // Single pushes (promoting).
            for_each_or_count!(pawn_utils::forward(unpinned & promo_pawns, step) & quiet_mask, 4, to => {
                // SAFETY: `to` is a shift of an on-board pawn by `step`.
                let from = unsafe { offset(to, step.neg()) };
                emit!(move_flags::PromotionKnight, from, to);
                emit!(move_flags::PromotionBishop, from, to);
                emit!(move_flags::PromotionRook, from, to);
                emit!(move_flags::PromotionQueen, from, to);
            });

            // Double pushes: the middle square just needs to be empty; the
            // destination must satisfy the quiet/block mask.
            let dbl_from = (unpinned & start_bb) & !pawn_utils::backward(s.occ, step);
            emit_shift!(move_flags::DoublePawnPush, pawn_utils::forward(dbl_from, dstep) & quiet_mask, dstep);

            // Captures (non-promoting): west and east, guarding against file wrap.
            emit_shift!(
                move_flags::Capture,
                pawn_utils::forward((unpinned & non_promo) & !a_file, west) & capture_mask,
                west
            );
            emit_shift!(
                move_flags::Capture,
                pawn_utils::forward((unpinned & non_promo) & !h_file, east) & capture_mask,
                east
            );

            // Captures (promoting).
            for_each_or_count!(pawn_utils::forward((unpinned & promo_pawns) & !a_file, west) & capture_mask, 4, to => {
                // SAFETY: `to` is a shift of an on-board pawn by `west`.
                let from = unsafe { offset(to, west.neg()) };
                emit_capture_promos!(from, to);
            });
            for_each_or_count!(pawn_utils::forward((unpinned & promo_pawns) & !h_file, east) & capture_mask, 4, to => {
                // SAFETY: `to` is a shift of an on-board pawn by `east`.
                let from = unsafe { offset(to, east.neg()) };
                emit_capture_promos!(from, to);
            });

            // Pinned pawns: restrict every move to the pin ray.
            for from in pinned {
                let from_bb = Bitboard::from(from);
                let mask = pin_mask(from, from_bb, s.blockers, s.king_sq);
                let promo = !(from_bb & promo_bb).is_empty();

                let push = pawn_utils::forward(from_bb, step) & quiet_mask & mask;
                if let Some(to) = push.lsb() {
                    if promo {
                        emit!(move_flags::PromotionKnight, from, to);
                        emit!(move_flags::PromotionBishop, from, to);
                        emit!(move_flags::PromotionRook, from, to);
                        emit!(move_flags::PromotionQueen, from, to);
                    } else {
                        emit!(move_flags::Quiet, from, to);
                    }
                }

                if !(from_bb & start_bb).is_empty() {
                    let middle = pawn_utils::forward(from_bb, step);
                    if (middle & s.occ).is_empty() {
                        let dbl = pawn_utils::forward(middle, step) & quiet_mask & mask;
                        if let Some(to) = dbl.lsb() {
                            emit!(move_flags::DoublePawnPush, from, to);
                        }
                    }
                }

                let caps = pawn::lookup_attacks(from, us) & capture_mask & mask;
                for_each_or_count!(caps, if promo { 4 } else { 1 }, to => {
                    if promo {
                        emit_capture_promos!(from, to);
                    } else {
                        emit!(move_flags::Capture, from, to);
                    }
                });
            }
        } else {
            // Few pawns: a per-pawn loop avoids the batch path's fixed overhead.
            for from in pawns {
                let from_bb = Bitboard::from(from);
                let mask = pin_mask(from, from_bb, s.blockers, s.king_sq);
                let promo = !(from_bb & promo_bb).is_empty();

                let push = pawn_utils::forward(from_bb, step) & quiet_mask & mask;
                if let Some(to) = push.lsb() {
                    if promo {
                        emit!(move_flags::PromotionKnight, from, to);
                        emit!(move_flags::PromotionBishop, from, to);
                        emit!(move_flags::PromotionRook, from, to);
                        emit!(move_flags::PromotionQueen, from, to);
                    } else {
                        emit!(move_flags::Quiet, from, to);
                    }
                }

                if !(from_bb & start_bb).is_empty() {
                    let middle = pawn_utils::forward(from_bb, step);
                    if (middle & s.occ).is_empty() {
                        let dbl = pawn_utils::forward(middle, step) & quiet_mask & mask;
                        if let Some(to) = dbl.lsb() {
                            emit!(move_flags::DoublePawnPush, from, to);
                        }
                    }
                }

                let caps = pawn::lookup_attacks(from, us) & capture_mask & mask;
                for_each_or_count!(caps, if promo { 4 } else { 1 }, to => {
                    if promo {
                        emit_capture_promos!(from, to);
                    } else {
                        emit!(move_flags::Capture, from, to);
                    }
                });
            }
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
                let legal = {
                    let board = &mut pos.board.borrow_mut(token).0;
                    let captured = board.remove_piece(cap);
                    board.move_piece(from, tgt);
                    let occ_after = board.pieces.get_occupancy();
                    let enemy_after = piece_array(&board.pieces, !us);
                    let legal = attackers_to(s.king_sq, occ_after, !us, &enemy_after).is_empty();
                    board.move_piece(tgt, from);
                    board.put_piece(cap, captured);
                    legal
                };
                if legal {
                    emit!(move_flags::EnPassant, from, tgt);
                }
            }
        }
    }

    // Castling is decided before the king moves. When a castling path is
    // empty, castling has to test f1/d1 (f8/d8) anyway, so that square is
    // taken out of the king loop and tested once below, for both the king
    // move there and the castle. The loop itself stays untouched.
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
            emit!(move_flags::KingMove<move_flags::Quiet>, s.king_sq, to);
        });
        emit_captures!(s.king_sq, safe & s.them_bb, KingMove);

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

/// Parse a FEN into a board, the side to move, and the castling-rights bitmask.
/// Syntax only; `LegalBoard::parse` adds the checks move generation relies on.
fn parse_fen(fen: &str) -> Result<(Board, RtSide, RtCastling), FenParseError> {
    let FenParts {
        pieces,
        turn,
        castling,
        ep_target,
        ..
    } = FenImport(&mut Tokenizer::new(fen)).parts()?;

    let board = Board {
        pieces,
        ep_square: EpCaptureSquare::from((ep_target, !turn)),
    };

    let side = RtSide::from(turn);

    Ok((board, side, castling))
}

macro_rules! perft_fen_dispatch {
    ($cell:expr, $token:expr, $depth:expr, $side:expr, $castling:expr, $ep:ty) => {
        perft_fen_dispatch!(@arm $cell, $token, $depth, $side, $castling, $ep;
            (_0000, 0b0000), (_0001, 0b0001), (_0010, 0b0010), (_0011, 0b0011),
            (_0100, 0b0100), (_0101, 0b0101), (_0110, 0b0110), (_0111, 0b0111),
            (_1000, 0b1000), (_1001, 0b1001), (_1010, 0b1010), (_1011, 0b1011),
            (_1100, 0b1100), (_1101, 0b1101), (_1110, 0b1110), (_1111, 0b1111))
    };
    (@arm $cell:expr, $token:expr, $depth:expr, $side:expr, $castling:expr, $ep:ty; $(($st:ident, $mask:literal)),* $(,)?) => {{
        match ($side, $castling) {
            $(
                (RtSide::White, $mask) => perft(Pos::<turns::White, castling::$st, $ep>::new($cell), $token, $depth),
                (RtSide::Black, $mask) => perft(Pos::<turns::Black, castling::$st, $ep>::new($cell), $token, $depth),
            )*
            _ => unreachable!("invalid castling mask"),
        }
    }};
}

/// Run perft from an arbitrary FEN string.
pub fn perft_fen(fen: &str, depth: u8) -> u64 {
    let (board, side, castling) = LegalBoard::parse(fen).expect("Invalid FEN");
    let castling = castling.v();
    let has_ep = board.0.ep_square.is_some();
    GhostToken::new(|mut token| {
        let cell = GhostCell::new(board);
        if has_ep {
            perft_fen_dispatch!(&cell, &mut token, depth, side, castling, ep_squares::Some)
        } else {
            perft_fen_dispatch!(&cell, &mut token, depth, side, castling, ep_squares::None)
        }
    })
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
            let (board, side, castling) = parse_fen(fen).unwrap();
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
