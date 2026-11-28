# Certificate issuance (ACME): requirements

Write an rdra-ish model (one file, `model.rdra`) of how a certificate authority processes orders,
following the status rules below (they paraphrase RFC 8555, sections 7.1 and 7.4). Use exactly
these identifiers, because other files will refer to them.

Entities:
- `Order`: `id: Int @pk`, `status: Enum(pending, ready, processing, valid, invalid)`, default `pending`.
- `Authorization`: `id: Int @pk`, `status: Enum(pending, valid, invalid, deactivated, expired, revoked)`,
  default `pending`. Each authorization belongs to one order: `relate(Authorization, Order, N:1)`.
- `Challenge`: `id: Int @pk`, `status: Enum(pending, processing, valid, invalid)`, default `pending`.
  Each challenge belongs to one authorization: `relate(Challenge, Authorization, N:1)`.

Use cases (exact names; add others only if a rule below needs them):
`NewOrder` (creates an order), `AddAuthorization` (creates an authorization of an order),
`AddChallenge` (creates a challenge of an authorization), `RespondToChallenge`, `RetryChallenge`,
`ValidateChallenge`, `FailChallenge`, `AuthorizeByChallenge`, `FailAuthorization`,
`DeactivateAuthorization`, `ExpireAuthorization`, `RevokeAuthorization`, `MarkReady`, `Finalize`,
`IssueCertificate`, `FailOrder`, `ExpireOrder`.

Status rules:
1. A challenge starts `pending`. When the client responds it becomes `processing`. The server may
   attempt validation several times while it is `processing`. It then becomes `valid` or `invalid`.
2. An authorization starts `pending`. It becomes `valid` when one of its challenges is `valid`, and
   `invalid` when one of its challenges is `invalid`. A `valid` authorization can later become
   `expired`, `deactivated` (by the client) or `revoked` (by the server). Every authorization has an
   expiry time: after it, the server considers the authorization invalid.
3. The server creates an order's authorizations together with the order, while the order is
   `pending`.
4. An order starts `pending`. It becomes `ready` when it has authorizations and all of them are
   `valid`. When the client finalizes a `ready` order it becomes `processing`. The server then issues
   the certificate, and the order becomes `valid`, but only while all its authorizations are still
   `valid`. If an authorization of the order fails (becomes invalid, deactivated, expired or revoked),
   or an error occurs, a `pending`, `ready` or `processing` order becomes `invalid`. Every order has an
   expiry time: after it, the server considers a `pending` or `ready` order invalid.

Properties to state in the model:
- A `valid` authorization has a `valid` challenge.
- A `ready` order has no `pending` authorization.
- A `processing` order eventually becomes `valid` or `invalid`, provided issuing and failing it are
  not starved.

Every use case must be able to run, and no order, authorization or challenge may get stuck in a
status that is not final.
