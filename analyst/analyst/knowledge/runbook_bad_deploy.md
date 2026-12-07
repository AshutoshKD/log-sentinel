# Runbook: Regression introduced by a bad deploy

## Symptoms
Previously unseen log templates appear (new exception types such as "NullPointerException in OrderService.process at line <*>" or
"Deserialization failed for payload schema v<*>"). Error rate rises right after a release. New-template count is non-zero.

## Likely causes
- Code defect in the new release (null handling, schema/contract change).
- Incompatible payload versions between producer and consumer services.
- Missing feature flag or configuration in the new environment.

## Remediation
1. Correlate the anomaly start time with the deploy timeline; the first new template usually names the failing component.
2. Roll back the release (or disable the feature flag) first, investigate second.
3. Capture a failing payload and add a regression test.
4. Run schema compatibility checks in CI and use canary releases to catch this earlier.
