# Past incidents

## INC-1042 Checkout 500s after pool misconfiguration
Error rate reached 38%. Templates "Connection pool exhausted for db-primary" and "Failed to acquire database connection". Root cause: a config change
reduced max pool size from 100 to 10. Fix: reverted configuration; added a pool-size lint check in CI. Time to recover: 14 minutes.

## INC-1077 Payment latency spike
Mean latency rose 9x, p95 above 2s, warnings "Slow response from payment-gateway". Root cause: gateway vendor degraded in one region.
Fix: enabled circuit breaker and failed over to the secondary gateway. Time to recover: 31 minutes.

## INC-1103 NullPointerException after release 4.18
New templates "NullPointerException in OrderService.process" appeared 2 minutes after deploy. Root cause: optional field assumed non-null.
Fix: rollback to 4.17, patch and re-release with a regression test. Time to recover: 9 minutes.

## INC-1121 Traffic collapse from expired certificate
Log volume dropped 92% and the load balancer reported "No healthy upstream available". Root cause: expired internal TLS certificate on the ingress tier.
Fix: rotated certificate; added expiry alerts at 30/14/7 days. Time to recover: 22 minutes.

## INC-1150 Schema mismatch between orders and billing
"Deserialization failed for payload schema v<*>" errors after billing deployed schema v7 while orders still produced v6.
Fix: backward-compatible parser deployed to billing; contract tests added. Time to recover: 40 minutes.
