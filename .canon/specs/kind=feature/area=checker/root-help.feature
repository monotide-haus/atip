Feature: The length of the root help
  # canon: {"schema":1,"at":"2026-12-29T13:03:19Z","actor":{"agent_id":"atip-help-budget"}}

  # canon: {"schema":1,"at":"2026-12-29T13:03:19Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:root-help-length
  @case:happy
  @proof:package
  @flow:root-help-length.F1
  @checker.root-help.01
  Scenario: A root help of exactly 10,000 characters passes, counted in characters and not bytes
    Given a tool that declares contract 2.1
    And its root help is exactly 10,000 code points, most of them two bytes long
    When its author runs atip check against it at L1
    Then L1.help-length passes

  # canon: {"schema":1,"at":"2026-12-29T13:03:19Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:root-help-length
  @case:failure
  @proof:package
  @flow:root-help-length.F1
  @checker.root-help.02
  Scenario: A root help of 10,001 characters fails the level of a 2.1 tool and says what to do
    Given a tool that declares contract 2.1
    And its root help is 10,001 code points
    When its author runs atip check against it at L1
    Then L1.help-length fails and the level is not met
    And the failure names 10001 characters, the limit of 10000 and groups

  # canon: {"schema":1,"at":"2026-12-29T13:03:19Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:root-help-length
  @case:happy
  @proof:package
  @flow:root-help-length.F2
  @checker.root-help.03
  Scenario: A tool that declares 2.0 is advised of a longer root help and still meets the level
    Given a tool that declares contract 2.0
    And its root help is 10,001 code points
    When its author runs atip check against it at L1
    Then L1.help-length is reported as a failed SHOULD
    And the level is met
