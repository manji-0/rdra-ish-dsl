# microblog-oidc

microblog-oidc models a microblog whose members sign in with an OpenID Provider (OP). It has
two layers. The protocol layer is OpenID Connect between the microblog, which is the Relying
Party (RP), and the OP: sign-in with the authorization code flow, token expiry and refresh
with rotation and reuse detection, and sign-out with revocation. The app layer is the
microblog itself: posts and likes.

In the protocol layer each party moves its own rows and waits for the other's. The OP issues
and refreshes tokens only for a session that asks, and the session moves on only when the
OP's tokens let it. Both sides cycle: a member signs in again after signing out, and the
access token is refreshed after each expiry. No status of the protocol layer only rises. The
sample is the test case for checking the two sides of such a cone apart (#682), and for
splitting a model by layer (#683).

"Core §x" is OpenID Connect Core 1.0. Every status name and lifetime is the model's
assumption.

```sh
rdra-ish check samples/microblog-oidc
rdra-ish verify samples/microblog-oidc
rdra-ish check samples/microblog-oidc --guards
rdra-ish diagram samples/microblog-oidc --kind state --entity AppSession
```

## Layers

| Layer | Files | Entities | Reads of the other layer |
|---|---|---|---|
| Protocol (OIDC) | `shared/protocol.rdra`, `shared/rules.rdra`, `buc/buc_oidc_signin.rdra`, `buc/buc_oidc_refresh.rdra`, `buc/buc_oidc_signout.rdra` | `MemberAccount`, `AppSession` (the RP's), `Grant`, `AuthorizationCode`, `AccessToken`, `RefreshToken` (the OP's) | none |
| App (microblog) | `shared/app.rdra`, `buc/buc_app_posts.rdra`, `buc/buc_app_likes.rdra` | `Post`, `Like` | `AppSession.status == authenticated` and `AccessToken.status == valid`, through `AuthorSignedIn` and `LikerSignedIn` |

No app use case writes a protocol row, and no protocol use case reads an app row. Within the
protocol layer, the RP's use cases write `AppSession` and read the tokens; the OP's write the
code and the tokens and read `AppSession`. `shared/parties.rdra` declares the two sides as
the parties `OpenIdProvider` (`Grant`, `AuthorizationCode`, `AccessToken`, `RefreshToken`)
and `RelyingParty` (`MemberAccount`, `AppSession`, `Post`, `Like`):

| Side | Use case | Writes | Waits for |
|---|---|---|---|
| RP | `StartSignIn` | `AppSession` anonymous → authorizing | |
| OP | `IssueCode` | `AuthorizationCode` → issued | the session authorizing |
| OP | `RedeemCode` | code → redeemed; access token → valid; refresh token → active | the session authorizing |
| RP | `CompleteSignIn` | `AppSession` authorizing → authenticated | the access token valid |
| OP | `ExpireAccessToken` | access token valid → expired | (a timer) |
| RP | `NoticeExpiredToken` | `AppSession` authenticated → token_expired | the access token expired |
| RP | `StartRefresh` | `AppSession` token_expired → refreshing | the access token expired and its refresh token live, on one grant |
| OP | `RefreshTokens` | access token expired → valid; refresh token → rotated | the session refreshing |
| RP | `ResumeSession` | `AppSession` refreshing → authenticated | the access token valid |
| OP | `DetectRefreshTokenReuse` | refresh token rotated → revoked; access token → revoked | |
| RP | `RejectRefresh` | `AppSession` refreshing → logged_out | the refresh token revoked |
| RP | `SignOut` | `AppSession` → logged_out | |
| OP | `RevokeTokens` | access token and refresh token → revoked | the session logged_out |
| RP | `DropRevokedSession` | `AppSession` → logged_out | the access token revoked |
| RP | `ClearSession` | `AppSession` logged_out → anonymous | the refresh token revoked |

`CanRefresh`, the guard of `StartRefresh`, compares the access token and the refresh token,
siblings under `Grant`, in one condition. Its path ends in a brace,
`.along(AppSession, Grant, {AccessToken, RefreshToken})` (#688), so both are the tokens of the
session's own grant, and `check` reports no `UnjoinedGuardRead` for it.

## Scenarios

| Scenario | Specification | BUC | Use cases |
|---|---|---|---|
| Sign-in with the authorization code flow | Core §3.1 | `BucSignIn` | `StartSignIn`, `IssueCode`, `RedeemCode`, `CompleteSignIn`, `ExpireCode` |
| Access token expiry and refresh with rotation | Core §12; RFC 9700 §4.14.2 | `BucRefresh` | `ExpireAccessToken`, `NoticeExpiredToken`, `StartRefresh`, `RefreshTokens`, `ResumeSession` |
| Reuse of a rotated refresh token | RFC 9700 §4.14.2 | `BucRefresh` | `DetectRefreshTokenReuse`, `RejectRefresh`, `DropRevokedSession` |
| Sign-out with revocation | RFC 7009 §2.1 | `BucSignOut` | `SignOut`, `RevokeTokens`, `ClearSession` |
| Posts: draft, publish, edit, unpublish, delete, timeline | (app) | `BucPosts` | `WritePost`, `PublishPost`, `EditPost`, `UnpublishPost`, `DeletePost`, `ReadTimeline` |
| Likes | (app) | `BucLikes` | `LikePost`, `WithdrawLike`, `LikeAgain` |

## Modeling choices

- **Every protocol row exists from the start, one per member.** No use case creates a
  session, a grant, or a token: each is pre-existing, joined 1:1 down from `MemberAccount`
  (`AppSession`, then `Grant`, then the code and the two tokens), and a status of `none` is
  a slot the OP has not filled yet. A new sign-in reuses the slots, so the statuses cycle
  instead of new rows piling up. The code and the two tokens are declared `@per(Grant)`,
  which adds the `none` status and the 1:1 key to the grant (the language reference, "One row
  per parent"); the system is the one the explicit encoding built.
- **The member entity is `MemberAccount`.** The actor is `Member`. The two could share the
  name, since a name resolves by the kind of the slot it is written in, but the sample keeps
  the entity's name, which the rule names (`Unique_AppSession_MemberAccount`) and the
  diagrams carry.
- **One row per token family.** `AccessToken` is the token most recently issued; a refresh
  or a new sign-in makes it valid again. `RefreshToken` is the rotation family: a refresh
  moves it to `rotated` (an older value now exists), and that older value coming back
  (`DetectRefreshTokenReuse`) revokes the family and its access token, as in
  `samples/oidc-auth`.
- **The two parties are separate transactions.** The OP's token response and the RP's
  session update are two use cases. So `RedeemCode` leaves the session `authorizing`, and
  `CompleteSignIn` signs the member in only once the access token is valid. A single use case
  for both would hide the mutual dependency in one action.
- **The two sides are parties, not systems with APIs.** `OpenIdProvider` and `RelyingParty`
  contain no API, so their `owns` change no step: an invoked API's writes would be one
  transaction group, and a use case invoking both sides would split into steps. Each use case
  writes one party's rows, which `check` confirms (`UseCaseWritesAcrossParties` would report
  one that wrote both), and guards read across freely.
- **`Grant` joins the OP's rows.** Each OP use case that writes several token rows also
  `updates` the grant, so the rows it writes are one grant's, and its guard on `AppSession`
  reads the grant's session.
- **The app layer reads one condition.** `AuthorSignedIn` and `LikerSignedIn` say the same
  thing from a post and from a like: the member's session is `authenticated` and its access
  token `valid`. Posts and likes have lifecycles of their own and never wait for anything
  else in the protocol.

## Rules

`shared/rules.rdra` holds five rules over the protocol layer; the use case files hold eleven
`after` assertions. `rdra-ish check samples/microblog-oidc --guards` drops each guard in turn
and lists the rules that then fail:

| Rule | Protected by |
|---|---|
| No access token stays valid once its refresh token family is revoked | the arms of `RefreshTokens`, `DetectRefreshTokenReuse`, and `RevokeTokens` |
| A session is signed in only on an access token the OP issued | `TokensIssued` on `CompleteSignIn` (RP waits for OP) |
| The OP issues a fresh access token only to a session that asked for one | `SessionRefreshing` on `RefreshTokens`, `SessionAuthorizing` on `RedeemCode` (OP waits for RP), `TokenExpired` on `NoticeExpiredToken` (RP waits for OP) |
| A signed-out session holds no valid access token | `SessionAuthorizing` on `RedeemCode`, `FamilyRevokedAtOp` on `ClearSession` |
| A signed-out session holds no live refresh token | `SessionAuthorizing` on `RedeemCode`, `FamilyRevokedAtOp` on `ClearSession` |
| A refresh rotates the family and issues a fresh access token | the arms of `RefreshTokens` |
| A reused rotated refresh token revokes its family and its access token | the arms of `DetectRefreshTokenReuse` |
| Publishing leaves the post on the timeline | the arm of `PublishPost` |
| An edit is made to a published post and marks it edited | `PostPublished` on `EditPost` |
| A like is given to a published post | `LikedPostPublished` on `LikePost` |
| A post is written only while its author is signed in with a valid access token | `AuthorSignedIn` on `WritePost` |
| A post is published only while its author is signed in with a valid access token | `AuthorSignedIn` on `PublishPost` |
| A post is edited only while its author is signed in with a valid access token | `AuthorSignedIn` on `EditPost` |
| A post is taken back to draft only while its author is signed in with a valid access token | `AuthorSignedIn` on `UnpublishPost` |
| A post is deleted only while its author is signed in with a valid access token | `AuthorSignedIn` on `DeletePost` |
| A like is given only while the liker is signed in with a valid access token | `LikerSignedIn` on `LikePost` |

The sign-in assertions read `AppSession` and `AccessToken`, which no step of a post or like use
case binds. Each is read on the rows the guard's `.along(...)` joins to the run's post or like
(`AuthorSignedIn` from `Post`, `LikerSignedIn` from `Like`, through `MemberAccount`,
`AppSession`, and `Grant`): the author's or liker's session and token.

## Verification

`verify` runs at its default two instances per entity and proves every state rule with z3
for any number of rows. On one Linux machine it takes about 8 s and 220 MB. The protocol
cones hold 13 vars and 4,489 states; the largest runs are the app cones, whose
sub-lifecycle holds both members' protocol rows.

`RDRA_ISH_SPLIT_STATS=1` shows the mutual dependency: on each protocol cone the reduction
keeps both parties in T, since each side reads the other's status and neither status is
monotone. Checking one side against a havoc of the other would leave T at 2 of 11 vars on
the session's cone, reading back `AppSession.status`, and at 9 of 11 on the token cones,
reading back `AccessToken.status` and `RefreshToken.status`.

## Known gaps

- **Withdrawing and liking again state no sign-in rule.** `LikerSignedIn` guards
  `WithdrawLike` and `LikeAgain`, and `--guards` lists it there as protecting no rule. An
  `after` assertion on either would read the like's status beside both members' protocol rows,
  a cone of over 700,000 states at two instances, past what the engine-equivalence test
  compares with TLC at that bound. The assertions above add one cone, of 2,759 states, to
  the ones the sample had.
- **One session per member.** A member who signs in on two devices would need a second
  session row and a second grant; the model keeps one of each.
- **Revocation is atomic at the OP.** `RevokeTokens` and `DetectRefreshTokenReuse` take the
  family and its access token down in one step. `samples/oidc-auth` models the cascade as
  separate use cases.
