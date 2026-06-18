// A complete, legal-move chess engine that runs inside the acacia headless play
// backend. The agent drives it by writing the `Command` string field (the
// editor's SendCommand route); the engine reads it each frame, validates the
// move against fully generated legal moves, applies it, and republishes the
// position so the agent can read it back from PlayStateSnapshot.
//
// Declared in the global namespace so the simple class name "ChessGame" equals
// its fully-qualified name, matching both the node file `[node.scripts.ChessGame]`
// key and the field-map name lookup the command channel uses.
//
// Move notation is UCI coordinate form: "e2e4", promotion "e7e8q", castling as
// the king's two-square move "e1g1"/"e1c1". "reset" restarts the game.

using System;
using System.Collections.Generic;
using System.Text;
using Acacia.Engine;

public sealed partial class ChessGame : AcaciaScript3D, IUpdate, IStart
{
    // ---- Public sync surface (in/out) --------------------------------------

    /// Input: a UCI move ("e2e4"), a promotion ("e7e8q"), or "reset". Consumed
    /// and cleared each frame after it is processed.
    public string Command = "";

    /// Output: FEN of the current position.
    public string Board = "";

    /// Output: game state — "white_to_move", "black_to_move", "white_in_check",
    /// "black_in_check", "checkmate:white_wins", "checkmate:black_wins",
    /// "stalemate", "draw:fifty_move", "draw:repetition", "draw:insufficient",
    /// or "illegal:<cmd>" when a rejected move leaves the position unchanged.
    public string Status = "white_to_move";

    /// Output: the last move applied, in UCI form.
    public string LastMove = "";

    /// Output: number of half-moves (plies) applied since the game started.
    public int MoveNumber = 0;

    // ---- Engine state ------------------------------------------------------

    private State _state;
    private bool _initialized;
    private bool _gameOver;
    private readonly List<string> _history = new();

    public void Start() => EnsureInit();

    public void Update()
    {
        EnsureInit();

        if (string.IsNullOrEmpty(Command))
        {
            return;
        }
        string cmd = Command.Trim();
        Command = ""; // consume so it is not reprocessed next frame
        if (cmd.Length == 0)
        {
            return;
        }

        if (cmd.Equals("reset", StringComparison.OrdinalIgnoreCase))
        {
            Reset();
            Debug.LogError("reset -> startpos", "ChessGame");
            LogBoard();
            return;
        }

        if (_gameOver)
        {
            Status = "illegal:" + cmd;
            Debug.LogError($"rejected '{cmd}': game is over ({Board})", "ChessGame");
            return;
        }

        ApplyCommand(cmd);
    }

    private void EnsureInit()
    {
        if (_initialized)
        {
            return;
        }
        Reset();
        _initialized = true;
    }

    private void Reset()
    {
        _state = State.Start();
        _gameOver = false;
        _history.Clear();
        _history.Add(_state.PositionKey());
        LastMove = "";
        MoveNumber = 0;
        Board = _state.Fen();
        Status = _state.WhiteToMove ? "white_to_move" : "black_to_move";
    }

    private void ApplyCommand(string cmd)
    {
        if (!TryParseUci(cmd, out int from, out int to, out char promo))
        {
            Status = "illegal:" + cmd;
            Debug.LogError($"rejected '{cmd}': not a UCI move", "ChessGame");
            return;
        }

        List<Move> legal = _state.GenerateLegalMoves();
        Move? chosen = null;
        foreach (Move m in legal)
        {
            if (m.From != from || m.To != to)
            {
                continue;
            }
            if (m.Promo != '\0')
            {
                // Promotion: match the requested piece, defaulting to queen.
                char want = promo == '\0' ? 'q' : char.ToLowerInvariant(promo);
                if (char.ToLowerInvariant(m.Promo) != want)
                {
                    continue;
                }
            }
            chosen = m;
            break;
        }

        if (chosen == null)
        {
            Status = "illegal:" + cmd;
            Debug.LogError($"rejected '{cmd}': not a legal move for {(_state.WhiteToMove ? "white" : "black")}", "ChessGame");
            return;
        }

        bool moverWasWhite = _state.WhiteToMove;
        _state.Apply(chosen.Value);
        _history.Add(_state.PositionKey());

        MoveNumber += 1;
        LastMove = cmd;
        Board = _state.Fen();
        ComputeStatus(moverWasWhite);

        Debug.LogError($"{MoveNumber}. {(moverWasWhite ? "white" : "black")} {cmd} -> {Status}", "ChessGame");
        LogBoard();
    }

    private void ComputeStatus(bool moverWasWhite)
    {
        bool sideWhite = _state.WhiteToMove; // side now to move
        bool inCheck = _state.InCheck(sideWhite);
        List<Move> reply = _state.GenerateLegalMoves();

        if (reply.Count == 0)
        {
            if (inCheck)
            {
                Status = "checkmate:" + (moverWasWhite ? "white_wins" : "black_wins");
            }
            else
            {
                Status = "stalemate";
            }
            _gameOver = true;
            return;
        }

        if (_state.Halfmove >= 100)
        {
            Status = "draw:fifty_move";
            _gameOver = true;
            return;
        }
        if (RepetitionCount(_state.PositionKey()) >= 3)
        {
            Status = "draw:repetition";
            _gameOver = true;
            return;
        }
        if (_state.InsufficientMaterial())
        {
            Status = "draw:insufficient";
            _gameOver = true;
            return;
        }

        string color = sideWhite ? "white" : "black";
        Status = inCheck ? color + "_in_check" : color + "_to_move";
    }

    private int RepetitionCount(string key)
    {
        int n = 0;
        foreach (string k in _history)
        {
            if (k == key)
            {
                n++;
            }
        }
        return n;
    }

    private void LogBoard()
    {
        Debug.LogError("\n" + _state.Ascii(), "ChessBoard");
    }

    private static bool TryParseUci(string s, out int from, out int to, out char promo)
    {
        from = -1;
        to = -1;
        promo = '\0';
        if (s.Length != 4 && s.Length != 5)
        {
            return false;
        }
        if (!TrySquare(s[0], s[1], out from) || !TrySquare(s[2], s[3], out to))
        {
            return false;
        }
        if (s.Length == 5)
        {
            char p = char.ToLowerInvariant(s[4]);
            if (p != 'q' && p != 'r' && p != 'b' && p != 'n')
            {
                return false;
            }
            promo = p;
        }
        return true;
    }

    private static bool TrySquare(char file, char rank, out int sq)
    {
        sq = -1;
        if (file < 'a' || file > 'h' || rank < '1' || rank > '8')
        {
            return false;
        }
        sq = (rank - '1') * 8 + (file - 'a');
        return true;
    }

    // ---- Move ---------------------------------------------------------------

    private struct Move
    {
        public int From;
        public int To;
        public char Promo;   // '\0', or 'q'/'r'/'b'/'n' (lowercase) for promotions
        public bool EnPassant;
        public bool DoublePush;
        public int Castle;    // 0 = none, 1 = kingside, -1 = queenside
    }

    // ---- Board state + rules ------------------------------------------------

    private sealed class State
    {
        public char[] B = new char[64];
        public bool WhiteToMove;
        public bool WK, WQ, BK, BQ; // castling rights
        public int Ep;              // en-passant target square, -1 if none
        public int Halfmove;        // halfmove clock for the 50-move rule
        public int Fullmove;

        public static State Start()
        {
            var s = new State();
            const string back = "RNBQKBNR";
            for (int f = 0; f < 8; f++)
            {
                s.B[f] = back[f];          // rank 1
                s.B[8 + f] = 'P';          // rank 2
                for (int r = 2; r < 6; r++)
                {
                    s.B[r * 8 + f] = '.';  // empty ranks 3-6
                }
                s.B[48 + f] = 'p';         // rank 7
                s.B[56 + f] = char.ToLowerInvariant(back[f]); // rank 8
            }
            s.WhiteToMove = true;
            s.WK = s.WQ = s.BK = s.BQ = true;
            s.Ep = -1;
            s.Halfmove = 0;
            s.Fullmove = 1;
            return s;
        }

        public State Clone()
        {
            var s = new State();
            Array.Copy(B, s.B, 64);
            s.WhiteToMove = WhiteToMove;
            s.WK = WK; s.WQ = WQ; s.BK = BK; s.BQ = BQ;
            s.Ep = Ep; s.Halfmove = Halfmove; s.Fullmove = Fullmove;
            return s;
        }

        private static bool IsWhite(char p) => p >= 'A' && p <= 'Z';
        private static bool IsBlack(char p) => p >= 'a' && p <= 'z';
        private static bool IsEmpty(char p) => p == '.';
        private static bool OnBoard(int f, int r) => f >= 0 && f < 8 && r >= 0 && r < 8;
        private static int Sq(int f, int r) => r * 8 + f;
        private static int FileOf(int sq) => sq & 7;
        private static int RankOf(int sq) => sq >> 3;

        public int FindKing(bool white)
        {
            char k = white ? 'K' : 'k';
            for (int i = 0; i < 64; i++)
            {
                if (B[i] == k)
                {
                    return i;
                }
            }
            return -1;
        }

        public bool InCheck(bool white)
        {
            int king = FindKing(white);
            return king >= 0 && IsAttacked(king, !white);
        }

        /// True if `sq` is attacked by a piece of color `byWhite`.
        public bool IsAttacked(int sq, bool byWhite)
        {
            int f = FileOf(sq);
            int r = RankOf(sq);

            // Pawns.
            if (byWhite)
            {
                if (OnBoard(f - 1, r - 1) && B[Sq(f - 1, r - 1)] == 'P') return true;
                if (OnBoard(f + 1, r - 1) && B[Sq(f + 1, r - 1)] == 'P') return true;
            }
            else
            {
                if (OnBoard(f - 1, r + 1) && B[Sq(f - 1, r + 1)] == 'p') return true;
                if (OnBoard(f + 1, r + 1) && B[Sq(f + 1, r + 1)] == 'p') return true;
            }

            // Knights.
            int[,] kn = { { 1, 2 }, { 2, 1 }, { 2, -1 }, { 1, -2 }, { -1, -2 }, { -2, -1 }, { -2, 1 }, { -1, 2 } };
            char knight = byWhite ? 'N' : 'n';
            for (int i = 0; i < 8; i++)
            {
                int nf = f + kn[i, 0], nr = r + kn[i, 1];
                if (OnBoard(nf, nr) && B[Sq(nf, nr)] == knight) return true;
            }

            // King.
            char king = byWhite ? 'K' : 'k';
            for (int df = -1; df <= 1; df++)
            {
                for (int dr = -1; dr <= 1; dr++)
                {
                    if (df == 0 && dr == 0) continue;
                    int nf = f + df, nr = r + dr;
                    if (OnBoard(nf, nr) && B[Sq(nf, nr)] == king) return true;
                }
            }

            // Sliding: rook/queen orthogonally, bishop/queen diagonally.
            int[,] rookDirs = { { 1, 0 }, { -1, 0 }, { 0, 1 }, { 0, -1 } };
            if (RayHits(f, r, rookDirs, byWhite ? 'R' : 'r', byWhite ? 'Q' : 'q')) return true;
            int[,] bishopDirs = { { 1, 1 }, { 1, -1 }, { -1, 1 }, { -1, -1 } };
            if (RayHits(f, r, bishopDirs, byWhite ? 'B' : 'b', byWhite ? 'Q' : 'q')) return true;

            return false;
        }

        private bool RayHits(int f, int r, int[,] dirs, char p1, char p2)
        {
            int n = dirs.GetLength(0);
            for (int i = 0; i < n; i++)
            {
                int nf = f + dirs[i, 0], nr = r + dirs[i, 1];
                while (OnBoard(nf, nr))
                {
                    char c = B[Sq(nf, nr)];
                    if (!IsEmpty(c))
                    {
                        if (c == p1 || c == p2) return true;
                        break;
                    }
                    nf += dirs[i, 0];
                    nr += dirs[i, 1];
                }
            }
            return false;
        }

        public List<Move> GenerateLegalMoves()
        {
            var legal = new List<Move>();
            bool white = WhiteToMove;
            foreach (Move m in GeneratePseudoLegal())
            {
                State next = Clone();
                next.Apply(m);
                if (!next.InCheck(white))
                {
                    legal.Add(m);
                }
            }
            return legal;
        }

        private List<Move> GeneratePseudoLegal()
        {
            var moves = new List<Move>();
            bool white = WhiteToMove;
            for (int sq = 0; sq < 64; sq++)
            {
                char p = B[sq];
                if (IsEmpty(p)) continue;
                if (white && !IsWhite(p)) continue;
                if (!white && !IsBlack(p)) continue;

                char up = char.ToUpperInvariant(p);
                switch (up)
                {
                    case 'P': GenPawn(sq, white, moves); break;
                    case 'N': GenStep(sq, white, KnightDeltas, moves); break;
                    case 'K': GenStep(sq, white, KingDeltas, moves); GenCastle(white, moves); break;
                    case 'B': GenSlide(sq, white, BishopDeltas, moves); break;
                    case 'R': GenSlide(sq, white, RookDeltas, moves); break;
                    case 'Q': GenSlide(sq, white, RookDeltas, moves); GenSlide(sq, white, BishopDeltas, moves); break;
                }
            }
            return moves;
        }

        private static readonly int[,] KnightDeltas =
            { { 1, 2 }, { 2, 1 }, { 2, -1 }, { 1, -2 }, { -1, -2 }, { -2, -1 }, { -2, 1 }, { -1, 2 } };
        private static readonly int[,] KingDeltas =
            { { 1, 0 }, { -1, 0 }, { 0, 1 }, { 0, -1 }, { 1, 1 }, { 1, -1 }, { -1, 1 }, { -1, -1 } };
        private static readonly int[,] BishopDeltas = { { 1, 1 }, { 1, -1 }, { -1, 1 }, { -1, -1 } };
        private static readonly int[,] RookDeltas = { { 1, 0 }, { -1, 0 }, { 0, 1 }, { 0, -1 } };

        private bool IsOwn(char c, bool white) => white ? IsWhite(c) : IsBlack(c);
        private bool IsEnemy(char c, bool white) => white ? IsBlack(c) : IsWhite(c);

        private void GenStep(int sq, bool white, int[,] deltas, List<Move> moves)
        {
            int f = FileOf(sq), r = RankOf(sq);
            int n = deltas.GetLength(0);
            for (int i = 0; i < n; i++)
            {
                int nf = f + deltas[i, 0], nr = r + deltas[i, 1];
                if (!OnBoard(nf, nr)) continue;
                char c = B[Sq(nf, nr)];
                if (IsEmpty(c) || IsEnemy(c, white))
                {
                    moves.Add(new Move { From = sq, To = Sq(nf, nr) });
                }
            }
        }

        private void GenSlide(int sq, bool white, int[,] dirs, List<Move> moves)
        {
            int f = FileOf(sq), r = RankOf(sq);
            int n = dirs.GetLength(0);
            for (int i = 0; i < n; i++)
            {
                int nf = f + dirs[i, 0], nr = r + dirs[i, 1];
                while (OnBoard(nf, nr))
                {
                    char c = B[Sq(nf, nr)];
                    if (IsEmpty(c))
                    {
                        moves.Add(new Move { From = sq, To = Sq(nf, nr) });
                    }
                    else
                    {
                        if (IsEnemy(c, white)) moves.Add(new Move { From = sq, To = Sq(nf, nr) });
                        break;
                    }
                    nf += dirs[i, 0];
                    nr += dirs[i, 1];
                }
            }
        }

        private void GenPawn(int sq, bool white, List<Move> moves)
        {
            int f = FileOf(sq), r = RankOf(sq);
            int dir = white ? 1 : -1;
            int startRank = white ? 1 : 6;
            int promoRank = white ? 7 : 0;

            // Single push.
            int oneR = r + dir;
            if (OnBoard(f, oneR) && IsEmpty(B[Sq(f, oneR)]))
            {
                AddPawnMove(sq, Sq(f, oneR), oneR == promoRank, false, moves);
                // Double push.
                int twoR = r + 2 * dir;
                if (r == startRank && IsEmpty(B[Sq(f, twoR)]))
                {
                    moves.Add(new Move { From = sq, To = Sq(f, twoR), DoublePush = true });
                }
            }

            // Captures (including en passant).
            for (int side = -1; side <= 1; side += 2)
            {
                int cf = f + side, cr = r + dir;
                if (!OnBoard(cf, cr)) continue;
                int target = Sq(cf, cr);
                char c = B[target];
                if (!IsEmpty(c) && IsEnemy(c, white))
                {
                    AddPawnMove(sq, target, cr == promoRank, false, moves);
                }
                else if (target == Ep && Ep != -1)
                {
                    moves.Add(new Move { From = sq, To = target, EnPassant = true });
                }
            }
        }

        private void AddPawnMove(int from, int to, bool promote, bool _unused, List<Move> moves)
        {
            if (promote)
            {
                moves.Add(new Move { From = from, To = to, Promo = 'q' });
                moves.Add(new Move { From = from, To = to, Promo = 'r' });
                moves.Add(new Move { From = from, To = to, Promo = 'b' });
                moves.Add(new Move { From = from, To = to, Promo = 'n' });
            }
            else
            {
                moves.Add(new Move { From = from, To = to });
            }
        }

        private void GenCastle(bool white, List<Move> moves)
        {
            if (InCheck(white)) return; // cannot castle out of check
            if (white)
            {
                // King on e1 (sq 4). Kingside: f1,g1 empty, e1/f1/g1 safe.
                if (WK && IsEmpty(B[5]) && IsEmpty(B[6])
                    && !IsAttacked(4, false) && !IsAttacked(5, false) && !IsAttacked(6, false))
                {
                    moves.Add(new Move { From = 4, To = 6, Castle = 1 });
                }
                // Queenside: b1,c1,d1 empty, e1/d1/c1 safe.
                if (WQ && IsEmpty(B[1]) && IsEmpty(B[2]) && IsEmpty(B[3])
                    && !IsAttacked(4, false) && !IsAttacked(3, false) && !IsAttacked(2, false))
                {
                    moves.Add(new Move { From = 4, To = 2, Castle = -1 });
                }
            }
            else
            {
                // King on e8 (sq 60).
                if (BK && IsEmpty(B[61]) && IsEmpty(B[62])
                    && !IsAttacked(60, true) && !IsAttacked(61, true) && !IsAttacked(62, true))
                {
                    moves.Add(new Move { From = 60, To = 62, Castle = 1 });
                }
                if (BQ && IsEmpty(B[57]) && IsEmpty(B[58]) && IsEmpty(B[59])
                    && !IsAttacked(60, true) && !IsAttacked(59, true) && !IsAttacked(58, true))
                {
                    moves.Add(new Move { From = 60, To = 58, Castle = -1 });
                }
            }
        }

        public void Apply(Move m)
        {
            char piece = B[m.From];
            bool white = IsWhite(piece);
            bool isPawn = char.ToUpperInvariant(piece) == 'P';
            bool isCapture = !IsEmpty(B[m.To]) || m.EnPassant;

            int newEp = -1;

            // Move the piece.
            B[m.To] = piece;
            B[m.From] = '.';

            if (m.EnPassant)
            {
                // Remove the pawn that was passed.
                int capSq = white ? m.To - 8 : m.To + 8;
                B[capSq] = '.';
            }

            if (m.DoublePush)
            {
                newEp = white ? m.From + 8 : m.From - 8;
            }

            if (m.Castle != 0)
            {
                // Move the rook to the other side of the king.
                if (white)
                {
                    if (m.Castle == 1) { B[5] = 'R'; B[7] = '.'; }
                    else { B[3] = 'R'; B[0] = '.'; }
                }
                else
                {
                    if (m.Castle == 1) { B[61] = 'r'; B[63] = '.'; }
                    else { B[59] = 'r'; B[56] = '.'; }
                }
            }

            if (m.Promo != '\0')
            {
                char promoted = white ? char.ToUpperInvariant(m.Promo) : char.ToLowerInvariant(m.Promo);
                B[m.To] = promoted;
            }

            // Update castling rights.
            if (piece == 'K') { WK = false; WQ = false; }
            if (piece == 'k') { BK = false; BQ = false; }
            if (m.From == 0 || m.To == 0) WQ = false; // a1 rook
            if (m.From == 7 || m.To == 7) WK = false; // h1 rook
            if (m.From == 56 || m.To == 56) BQ = false; // a8 rook
            if (m.From == 63 || m.To == 63) BK = false; // h8 rook

            Halfmove = (isPawn || isCapture) ? 0 : Halfmove + 1;
            if (!white)
            {
                Fullmove += 1;
            }
            Ep = newEp;
            WhiteToMove = !white;
        }

        public bool InsufficientMaterial()
        {
            int pawns = 0, rooks = 0, queens = 0, knights = 0;
            int bishopsLight = 0, bishopsDark = 0;
            for (int sq = 0; sq < 64; sq++)
            {
                char p = char.ToUpperInvariant(B[sq]);
                switch (p)
                {
                    case 'P': pawns++; break;
                    case 'R': rooks++; break;
                    case 'Q': queens++; break;
                    case 'N': knights++; break;
                    case 'B':
                        if (((FileOf(sq) + RankOf(sq)) & 1) == 0) bishopsDark++;
                        else bishopsLight++;
                        break;
                }
            }
            if (pawns + rooks + queens > 0)
            {
                return false;
            }
            int bishops = bishopsLight + bishopsDark;
            int minors = bishops + knights;
            if (minors == 0) return true;              // K vs K
            if (minors == 1) return true;              // K+N or K+B vs K
            if (knights == 0 && (bishopsLight == 0 || bishopsDark == 0))
            {
                return true;                           // all bishops on one color
            }
            return false;
        }

        public string Fen()
        {
            var sb = new StringBuilder();
            for (int r = 7; r >= 0; r--)
            {
                int empty = 0;
                for (int f = 0; f < 8; f++)
                {
                    char c = B[Sq(f, r)];
                    if (IsEmpty(c))
                    {
                        empty++;
                    }
                    else
                    {
                        if (empty > 0) { sb.Append(empty); empty = 0; }
                        sb.Append(c);
                    }
                }
                if (empty > 0) sb.Append(empty);
                if (r > 0) sb.Append('/');
            }
            sb.Append(' ').Append(WhiteToMove ? 'w' : 'b').Append(' ');
            string castle = (WK ? "K" : "") + (WQ ? "Q" : "") + (BK ? "k" : "") + (BQ ? "q" : "");
            sb.Append(castle.Length == 0 ? "-" : castle).Append(' ');
            sb.Append(Ep == -1 ? "-" : SquareName(Ep)).Append(' ');
            sb.Append(Halfmove).Append(' ').Append(Fullmove);
            return sb.ToString();
        }

        public string PositionKey()
        {
            // FEN without the halfmove/fullmove counters: defines a repetition.
            var sb = new StringBuilder();
            for (int r = 7; r >= 0; r--)
            {
                for (int f = 0; f < 8; f++) sb.Append(B[Sq(f, r)]);
            }
            sb.Append(WhiteToMove ? 'w' : 'b');
            sb.Append(WK ? 'K' : '-').Append(WQ ? 'Q' : '-').Append(BK ? 'k' : '-').Append(BQ ? 'q' : '-');
            sb.Append(Ep);
            return sb.ToString();
        }

        public string Ascii()
        {
            var sb = new StringBuilder();
            for (int r = 7; r >= 0; r--)
            {
                sb.Append(r + 1).Append(' ');
                for (int f = 0; f < 8; f++)
                {
                    sb.Append(B[Sq(f, r)]).Append(' ');
                }
                sb.Append('\n');
            }
            sb.Append("  a b c d e f g h");
            return sb.ToString();
        }

        private static string SquareName(int sq)
        {
            return $"{(char)('a' + FileOf(sq))}{(char)('1' + RankOf(sq))}";
        }
    }
}
