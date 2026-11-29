# 支付链路重构审计报告

> 生成时间：2026-02-03 14:22
> 审计范围：`services/payment/*`（共 42 个文件）
> 结论：**存在 3 处高危问题，建议在本迭代内修复。**

## 一、概要

本次审计覆盖支付下单、回调、对账三个子域。整体结构与预期一致，但重试逻辑与幂等键的处理存在系统性缺陷。

| 子域 | 文件数 | 高危 | 中危 | 低危 |
|---|---|---|---|---|
| 下单 | 18 | 2 | 4 | 7 |
| 回调 | 13 | 1 | 3 | 2 |
| 对账 | 11 | 0 | 1 | 5 |
| **合计** | **42** | **3** | **8** | **14** |

## 二、高危问题

### 2.1 5xx 重试没有退避，会放大流量

`services/payment/retry.go:142-158` 的循环在收到 5xx 时立即重试，没有退避也没有上限。

```go
for {
    resp, err := client.Do(req)
    if err != nil || resp.StatusCode >= 500 {
        continue          // ← 没有退避、没有上限
    }
    return resp, nil
}
```

**建议**：指数退避 + 最大重试次数 + 熔断。

```go
backoff := time.Second
for attempt := 0; attempt < maxRetries; attempt++ {
    resp, err := client.Do(req)
    if err == nil && resp.StatusCode < 500 {
        return resp, nil
    }
    time.Sleep(backoff)
    backoff *= 2
}
return nil, ErrRetryExhausted
```

### 2.2 幂等键取自请求体，重放时不一致

幂等键由 `body.OrderId + body.Amount` 拼接。当上游重放经过金额格式化（`10.0` → `10.00`）后，键就变了，幂等失效。

**建议**：幂等键改为上游透传的 `X-Idempotency-Key`，缺失时拒绝请求。

### 2.3 对账任务在时区边界会漏单

对账按 `DATE(created_at)` 切片，而 `created_at` 以 UTC 存储、以本地时区切片，跨零点的订单会落在两个切片之外。

## 三、待办

- [x] 梳理重试调用点
- [x] 确认幂等键来源
- [ ] 修复退避与上限
- [ ] 幂等键改为请求头透传
- [ ] 对账切片统一改用 UTC 自然日
- [ ] 补 3 个回归测试

## 四、附：调用链

```
POST /order
  └─ OrderHandler.Create
       ├─ validator.Check        (ok)
       ├─ payClient.Charge       (⚠ 无退避)
       └─ eventBus.Publish       (ok)
```

## 五、其他观察

1. `config.yaml` 里 `retry.max` 是 0，但代码里当作「无限」，语义不一致。
2. 回调签名校验用了 `==` 比较，建议换 `hmac.Equal` 防时序攻击。
3. 部分错误只打了日志没上报指标，线上无法告警。

> 注：本报告由自动审计生成，个别结论建议人工复核。
