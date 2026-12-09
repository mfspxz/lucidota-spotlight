# Stripe leg — stood up 2026-12-09 (TEST MODE)

Account: "New business" (acct context on file), signed up by the operator
with admin@cutecity.cc; connector connected by OAuth. livemode: false —
live charges unlock only after the operator completes Stripe activation
(identity/business verification) in the Stripe dashboard.

Created and read back via the Stripe API:
- Product: prod_VmEGg0QdPqM4fu — "Spotlight — Pay What You Could"
  (post-call contribution; never during, no rate card, no meter).
- Price: price_1UkfoTBtvLIzSYoGfdeYfRkj — CAD, custom_unit_amount
  enabled, minimum CA$1.00, preset CA$10.00. Paying nothing creates no
  transaction at all, which is how the model handles "can't pay".
- Payment link: plink_1UkfoWBtvLIzSYoGjPiWy9UJ — active, CAD,
  https://buy.stripe.com/test_9B614mgIqe5fbtad1x2Nq00

Not proven: a completed checkout (the connector's reviewed operation set
does not include PaymentIntent create/confirm; the hosted page needs a
human with the test card). Payer-page render not eyeballed (JS checkout;
API read-back is the evidence).

Pre-live decisions for the operator/founder:
- Activate the account (KYC) to flip livemode.
- Tax: does Spotlight collect GST/HST? Stripe's own tooling requires the
  answer before a tax code can be set; tax_behavior is "unspecified"
  until then. Never guessed.
- The Rust backend's Stripe adapter still targets the seam; wiring it to
  this account's keys is the next engineering step after activation.
