| kind | label | entities | rule | applies_to | site |
| --- | --- | --- | --- | --- | --- |
| condition | The liker is signed in with a valid access token | AppSession\|AccessToken | (AppSession.status == Signed in, AccessToken.status == Valid).along(Like, MemberAccount, AppSession, Grant, AccessToken) | LikeAgain\|LikePost\|WithdrawLike | samples/microblog-oidc/buc/buc_app_likes.rdra:36 |
| condition | The liked post is published | Post | (Post.status == Published).along(Like, Post) | LikeAgain\|LikePost | samples/microblog-oidc/buc/buc_app_likes.rdra:39 |
| after | A like is given to a published post | Post | Post.status == Published | LikePost | samples/microblog-oidc/buc/buc_app_likes.rdra:56 |
| condition | The author is signed in with a valid access token | AppSession\|AccessToken | (AppSession.status == Signed in, AccessToken.status == Valid).along(Post, MemberAccount, AppSession, Grant, AccessToken) | DeletePost\|EditPost\|PublishPost\|UnpublishPost\|WritePost | samples/microblog-oidc/buc/buc_app_posts.rdra:48 |
| condition | The post is published | Post | Post.status == Published | EditPost | samples/microblog-oidc/buc/buc_app_posts.rdra:59 |
| after | Publishing leaves the post on the timeline | Post | Post.status == Published | PublishPost | samples/microblog-oidc/buc/buc_app_posts.rdra:106 |
| after | An edit is made to a published post and marks it edited | Post | Post.status == Published AND Post.edited_at == present | EditPost | samples/microblog-oidc/buc/buc_app_posts.rdra:107 |
| condition | The microblog asked to refresh | AppSession | AppSession.status == Refreshing the tokens | RefreshTokens | samples/microblog-oidc/buc/buc_oidc_refresh.rdra:53 |
| condition | The access token expired | AccessToken | (AccessToken.status == Expired).along(AppSession, Grant, AccessToken) | NoticeExpiredToken | samples/microblog-oidc/buc/buc_oidc_refresh.rdra:56 |
| condition | The OP issued a fresh access token | AccessToken | (AccessToken.status == Valid).along(AppSession, Grant, AccessToken) | ResumeSession | samples/microblog-oidc/buc/buc_oidc_refresh.rdra:59 |
| condition | The refresh token family is revoked | RefreshToken | (RefreshToken.status == Revoked).along(AppSession, Grant, RefreshToken) | RejectRefresh | samples/microblog-oidc/buc/buc_oidc_refresh.rdra:62 |
| after | A refresh rotates the family and issues a fresh access token | RefreshToken\|AccessToken | RefreshToken.status == Active, rotated AND AccessToken.status == Valid | RefreshTokens | samples/microblog-oidc/buc/buc_oidc_refresh.rdra:106 |
| after | A reused rotated refresh token revokes its family and its access token | RefreshToken\|AccessToken | RefreshToken.status == Revoked AND AccessToken.status == Revoked | DetectRefreshTokenReuse | samples/microblog-oidc/buc/buc_oidc_refresh.rdra:107 |
| condition | The microblog is waiting for the OP | AppSession | AppSession.status == Waiting for the OP | IssueCode\|RedeemCode | samples/microblog-oidc/buc/buc_oidc_signin.rdra:49 |
| condition | The OP issued a valid access token | AccessToken | (AccessToken.status == Valid).along(AppSession, Grant, AccessToken) | CompleteSignIn | samples/microblog-oidc/buc/buc_oidc_signin.rdra:52 |
| condition | The member signed out at the microblog | AppSession | AppSession.status == Signed out, tokens not yet revoked | RevokeTokens | samples/microblog-oidc/buc/buc_oidc_signout.rdra:42 |
| condition | The access token is revoked | AccessToken | (AccessToken.status == Revoked).along(AppSession, Grant, AccessToken) | DropRevokedSession | samples/microblog-oidc/buc/buc_oidc_signout.rdra:45 |
| condition | The OP revoked the refresh token family | RefreshToken | (RefreshToken.status == Revoked).along(AppSession, Grant, RefreshToken) | ClearSession | samples/microblog-oidc/buc/buc_oidc_signout.rdra:50 |
| forbidden | No access token stays valid once its refresh token family is revoked | AccessToken\|RefreshToken | AccessToken.status == Valid AND RefreshToken.status == Revoked |  | samples/microblog-oidc/shared/rules.rdra:11 |
| forbidden | A session is signed in only on an access token the OP issued | AppSession\|AccessToken | AppSession.status == Signed in AND AccessToken.status == Not issued |  | samples/microblog-oidc/shared/rules.rdra:14 |
| forbidden | The OP issues a fresh access token only to a session that asked for one | AppSession\|AccessToken | AppSession.status == Access token expired AND AccessToken.status == Valid |  | samples/microblog-oidc/shared/rules.rdra:17 |
| forbidden | A signed-out session holds no valid access token | AppSession\|AccessToken | AppSession.status == Signed out AND AccessToken.status == Valid |  | samples/microblog-oidc/shared/rules.rdra:21 |
| forbidden | A signed-out session holds no live refresh token | AppSession\|RefreshToken | AppSession.status == Signed out AND RefreshToken.status in (Active, never rotated, Active, rotated) |  | samples/microblog-oidc/shared/rules.rdra:23 |
