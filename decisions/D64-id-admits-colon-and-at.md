# D64. `id` and `parent` admit `:` and `@`: the pattern is `^[A-Za-z0-9._~:@-]+$`

Date: 2026-12-03 · Version: 2.0 (draft) · Where: `spec/ATIP-0018-operations.md` 1.4, `spec/ATIP-0019-input-document.md` 4.1 and 8, `spec/ATIP-0027-operation-design.md` 1.2, `spec/ATIP-0037-http-request.md` 3 and 4, `spec/registries/reserved-arguments.json`, the packages and `CHANGELOG.md`

The owner was asked (decision queue, 2026-12-03):

> item의 id와 parent가 받는 문자를 지금의 RFC 3986 unreserved(영숫자와 . _ ~ -)로 둘지, 경로 segment에 인코딩 없이 쓸 수 있는 ':'와 '@'까지 넓힐지 정해 주시오.

and chose the option:

> ':'와 '@'를 허용: ^[A-Za-z0-9._~:@-]+$

He added no words. The two options he did not choose were to keep the unreserved characters alone, so that a tool writes
its ids otherwise (canon writes `sha256~<hex>` and `name~version` on the command line, and a caller that copies an id
from a record converts it), and to admit any string and percent-encode it in the path, which leaves the path with `/`
encoded as `%2F` that proxies and frameworks decode differently, the problem the present rule was made to avoid.

The option's tradeoff as put to him (a translation from the Korean; the Korean is the record): a digest and
`name@version` become ids as they are. Only characters that RFC 3986 allows are added, so the path stays without
encoding. The cost is that the places that hold the pattern are changed and 0.4.1 and 0.3.1 are released; a caller of an
older version refuses, before it sends, an id that holds the new characters.

What it settles:

- The value of `id` and `parent` matches `^[A-Za-z0-9._~:@-]+$` on every binding. RFC 3986 3.3 gives the reason: a path
  segment is `pchar = unreserved / pct-encoded / sub-delims / ":" / "@"`, so `:` and `@` travel in a segment without
  percent-encoding. The one place RFC 3986 forbids a colon is the first segment of a relative-path reference, and a path
  of `atip/2` starts with `/{surface}/`.
- The other conditions on `id` and `parent` stay: neither is `.` or `..`, and an `id` is never the verb of an action on
  its collection (rule R2).

What it does not settle: the other characters that RFC 3986 allows in a segment (the sub-delimiters `!$&'()*+,;=`) stay
refused, and so does every character that needs percent-encoding.

The next points are the atip owner agent's choices, which the owner may change. The revision of `ATIP-0018`, `ATIP-0019`, `ATIP-0027` and
`ATIP-0037` that makes the change is `2.0`, class `major` by `ATIP-0000` 6.2: a value that a conforming tool had to refuse
with `INPUT_INVALID` is accepted, and a tool that still refuses it fails the new text. An HTTP client renders `:` and `@`
in a path segment and in `Location` as they are, not as `%3A` and `%40`: the text says that an `id` travels unencoded.
