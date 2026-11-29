# 支付链路重构 · 改动评审

> 分支 `feat/payment-refactor`，对比 `main`
> 涉及 2 个文件，+18 / −9

## 一、`services/payment/retry.go`

```diff
diff --git a/services/payment/retry.go b/services/payment/retry.go
index 3f2a1c9..b7e04d2 100644
--- a/services/payment/retry.go
+++ b/services/payment/retry.go
@@ -140,14 +140,22 @@ func (c *Client) doWithRetry(ctx context.Context, req *http.Request) (*http.Respo
-	for {
-		resp, err := c.http.Do(req)
-		if err != nil || resp.StatusCode >= 500 {
-			continue
-		}
-		return resp, nil
-	}
+	backoff := c.cfg.InitialBackoff
+	for attempt := 0; attempt < c.cfg.MaxRetries; attempt++ {
+		resp, err := c.http.Do(req)
+		if err == nil && resp.StatusCode < 500 {
+			return resp, nil
+		}
+		select {
+		case <-ctx.Done():
+			return nil, ctx.Err()
+		case <-time.After(backoff):
+		}
+		backoff *= 2
+		if backoff > c.cfg.MaxBackoff {
+			backoff = c.cfg.MaxBackoff
+		}
+	}
+	return nil, ErrRetryExhausted
```

**评审意见**：退避加上了上限，也接了 `ctx`，这两点是对的。但 `backoff *= 2` 在 `MaxBackoff` 很小时会过早饱和，建议加抖动（jitter）。

## 二、`services/payment/idempotency.go`

```diff
--- a/services/payment/idempotency.go
+++ b/services/payment/idempotency.go
@@ -12,7 +12,7 @@ func IdempotencyKey(body *OrderRequest) string {
-	return fmt.Sprintf("%s:%s", body.OrderID, body.Amount)
+	return strings.ToLower(strings.TrimSpace(body.OrderID))
 }
@@ -30,6 +30,13 @@ func (h *Handler) CreateOrder(w http.ResponseWriter, r *http.Request) {
 	key := r.Header.Get("X-Idempotency-Key")
+	if key == "" {
+		http.Error(w, "missing X-Idempotency-Key", http.StatusBadRequest)
+		return
+	}
 	if cached, ok := h.cache.Get(key); ok {
```

**评审意见**：✅ 幂等键改成请求头透传，缺失即 400，符合之前的设计结论。

## 三、结论

| 文件 | 状态 |
|---|---|
| `retry.go` | 需要补充 jitter |
| `idempotency.go` | 通过 |

以上两处建议改完后，我再跑一次对账验证。
