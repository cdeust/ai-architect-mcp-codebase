# PRD-01: Do not price a loan of an unknown item

## Summary

`2100-PRICE` of `OVERDUE` prices every loan that is late. A loan whose number is
blank must be left out.

## Affected symbols

- `2100-PRICE` (change_kind: modify)
