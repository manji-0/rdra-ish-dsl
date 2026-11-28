# Certificate issuance (ACME): modelling task

Write an rdra-ish model (one file, `model.rdra`) of the status lifecycle of ACME orders,
authorizations and challenges as RFC 8555 specifies it. Read the RFC for the rules:
https://www.rfc-editor.org/rfc/rfc8555.html , sections 7.1 (7.1.3 orders, 7.1.4 authorizations,
7.1.6 status changes) and 7.4 (applying for certificate issuance). You may fetch that URL and no
other web page.

Use exactly these identifiers, because other files will refer to them:
- `Order`: `id: Int @pk`, `status: Enum(pending, ready, processing, valid, invalid)`, default `pending`.
- `Authorization`: `id: Int @pk`, `status: Enum(pending, valid, invalid, deactivated, expired, revoked)`,
  default `pending`; `relate(Authorization, Order, N:1)`.
- `Challenge`: `id: Int @pk`, `status: Enum(pending, processing, valid, invalid)`, default `pending`;
  `relate(Challenge, Authorization, N:1)`.
- Use cases: `NewOrder`, `AddAuthorization`, `AddChallenge`, `RespondToChallenge`, `RetryChallenge`,
  `ValidateChallenge`, `FailChallenge`, `AuthorizeByChallenge`, `FailAuthorization`,
  `DeactivateAuthorization`, `ExpireAuthorization`, `RevokeAuthorization`, `MarkReady`, `Finalize`,
  `IssueCertificate`, `FailOrder`, `ExpireOrder`. Add others only if the RFC's rules need them.

The model must follow the RFC's status rules, every use case must be able to run, no object may get
stuck in a status the RFC does not treat as final, and the model must state as rules or properties:
a `valid` authorization has a `valid` challenge; a `ready` order has no `pending` authorization; a
`processing` order eventually becomes `valid` or `invalid`, provided issuing and failing it are not
starved.
