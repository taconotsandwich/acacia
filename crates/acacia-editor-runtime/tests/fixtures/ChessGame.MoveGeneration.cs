using System.Collections.Generic;

public sealed partial class ChessGame
{
    private sealed partial class State
    {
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

    }
}
