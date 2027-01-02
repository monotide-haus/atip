Feature: An operation that requires an idempotency key
  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:failure
  @proof:package
  @flow:required-key-code.F1
  @idempotency.required-key.01
  Scenario: A request without the key is refused with the tool's own code
    Given a tool whose operation requires the key and lists the own code
    When a caller sends a request without the key over HTTP or the CLI
    Then the refusal is IDEMPOTENCY_KEY_REQUIRED at the key, HTTP answers 400 and the CLI exits 2
    And nothing runs

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:failure
  @proof:package
  @flow:required-key-code.F1
  @idempotency.required-key.02
  Scenario: An operation that does not list the code answers a missing argument as before
    Given a tool whose operation requires the key and does not list the own code
    When a caller sends a request without the key
    Then the refusal is INPUT_INVALID with reason MISSING_ARGUMENT at the key, and HTTP answers 422

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:happy
  @proof:package
  @flow:required-key-code.F1
  @idempotency.required-key.03
  Scenario: A request with the key runs
    Given a tool whose operation requires the key and lists the own code
    When a caller sends a request with a key
    Then the operation runs once

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:failure
  @proof:package
  @flow:required-key-code.F2
  @idempotency.required-key.04
  Scenario: Behind another problem the refusal keeps the first one's code and each item has its own
    Given a tool whose operation requires an amount and then the key
    When a caller sends an empty request
    Then the refusal is INPUT_INVALID with reason MISSING_ARGUMENT at the amount
    And its details list the amount and, with the own code, the key

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:failure
  @proof:package
  @flow:required-key-code.F2
  @idempotency.required-key.05
  Scenario: Ahead of other problems the key gives the code and no value is repeated
    Given a tool whose operation requires the key and lists the own code
    When a caller leaves the key out and sends an unknown argument and a wrong value
    Then the refusal is IDEMPOTENCY_KEY_REQUIRED and the other items keep INPUT_INVALID with their reasons
    And no value of the request is in the answer

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:failure
  @proof:package
  @flow:required-key-code.F2
  @idempotency.required-key.06
  Scenario: An item of a CLI batch without the key is refused at its index before any item runs
    Given a CLI batch of two items whose second lacks the key
    When a caller sends it
    Then the refusal is IDEMPOTENCY_KEY_REQUIRED at the key of the second item
    And no item runs

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:happy
  @proof:package
  @flow:required-key-code.F3
  @idempotency.required-key.07
  Scenario: The documents of every binding mark the key required
    Given a tool whose operation requires the key and lists the own code
    When a developer reads the operation document, its input schema and the OpenAPI document
    Then each marks the key required, and the MCP tool list names the operation

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:failure
  @proof:package
  @flow:required-key-code.F3
  @idempotency.required-key.08
  Scenario: A call of the generated client without the key does not compile
    Given a client generated from a tool whose operation requires the key
    When a developer writes a call without the key
    Then the call does not compile

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:happy
  @proof:package
  @flow:required-key-code.F4
  @idempotency.required-key.09
  Scenario: An MCP server that gives the key shows nothing of it and runs a request without one
    Given an MCP server that gives idempotency keys
    When an agent reads the operation and calls it without a key
    Then nothing it reads names the key or the own code
    And the operation runs

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:failure
  @proof:package
  @flow:required-key-code.F4
  @idempotency.required-key.10
  Scenario: An MCP server that does not give the key answers the tool's own code
    Given an MCP server that does not give idempotency keys
    When an agent calls the operation without a key
    Then the result is an error with IDEMPOTENCY_KEY_REQUIRED at the key

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:happy
  @proof:package
  @flow:required-key-code.F5
  @idempotency.required-key.11
  Scenario: The checker accepts the own code at the required key the request lacks
    Given a recorded refusal with the own code at the required key the request lacks
    When the checker judges it
    Then it finds no problem with the pointer

  # canon: {"schema":1,"at":"2027-01-02T04:26:45Z","actor":{"agent_id":"atip-required-key","role":"implementer"}}
  @subject:required-key-code
  @case:failure
  @proof:package
  @flow:required-key-code.F5
  @idempotency.required-key.12
  Scenario: The checker refuses the own code at any other argument the request lacks
    Given a recorded refusal with the own code at a required or optional argument the request lacks, which is not the key
    When the checker judges it
    Then it reports that the pointer does not resolve
