>>SOURCE FORMAT IS FREE
identification division.
program-id. feecalc.
*> What a late loan costs. feereset starts a new run.
data division.
working-storage section.
01 ws-loans pic 9(7) value zero.
01 ws-weeks pic 9(3).
linkage section.
01 lk-days pic 9(3).
01 lk-fee pic s9(5)v99 comp-3.
procedure division using lk-days lk-fee.
start-it.
    add 1 to ws-loans
    call "daycount" using lk-days ws-weeks
    perform price-it varying ws-weeks from ws-weeks by -1 until ws-weeks = 0
    goback.
price-it.
    add 1.50 to lk-fee.
reset-it.
    entry "feereset"
    move zero to ws-loans
    goback.
end program feecalc.

identification division.
program-id. daycount.
data division.
linkage section.
01 lk-days pic 9(3).
01 lk-weeks pic 9(3).
procedure division using lk-days lk-weeks.
start-it.
    divide lk-days by 7 giving lk-weeks
    perform at-least-one
    goback.
at-least-one.
    if lk-weeks = 0 move 1 to lk-weeks end-if.
end program daycount.
