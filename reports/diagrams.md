# 订单状态机梳理

## 一、状态流转

```mermaid
flowchart TD
    A[待支付] -->|用户支付| B[已支付]
    A -->|超时 15min| C[已取消]
    B -->|风控拦截| D[待人工review]
    D -->|通过| E[已发货]
    D -->|驳回| C
    E -->|确认收货| F[已完成]
    B -->|用户退款| G[退款中]
    G -->|退款成功| H[已退款]
```

## 二、支付回调时序

```mermaid
sequenceDiagram
    participant U as 用户
    participant G as 网关
    participant P as 支付服务
    participant L as 账务
    U->>G: POST /pay
    G->>P: 创建订单
    P->>L: 冻结额度
    L-->>P: 冻结成功
    P-->>G: 返回支付链接
    G-->>U: 跳转收银台
```

## 三、坏掉的图（必须降级成源码，不能留白）

```mermaid
this is not valid mermaid at all {{{
```

## 四、普通代码块仍然正常

```go
func (s *OrderService) Pay(ctx context.Context, id string) error {
    return s.store.Tx(ctx, func(tx *Tx) error {
        return s.ledger.Freeze(tx, id)
    })
}
```
