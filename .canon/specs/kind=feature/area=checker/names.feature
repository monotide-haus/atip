Feature: The names of verbs and collections
  # canon: {"schema":1,"at":"2026-12-29T14:22:14Z","actor":{"agent_id":"atip-help-budget"}}

  # canon: {"schema":1,"at":"2026-12-29T14:22:14Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:closed-verbs
  @case:failure
  @proof:package
  @flow:closed-verbs.F1
  @checker.names.01
  Scenario: A wrong name of a 2.1 tool fails the level in the default run
    Given a tool that declares contract 2.1 with a declared word no operation uses
    When its author runs atip check without a deep run
    Then L1.names fails and the level is not met

  # canon: {"schema":1,"at":"2026-12-29T14:22:14Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:closed-verbs
  @case:happy
  @proof:package
  @flow:closed-verbs.F1
  @checker.names.02
  Scenario: The static modes judge the names without a deep run
    Given the same tool, or a spec file of its schema answers
    When its author runs atip check with --static, or with --static and --spec
    Then L1.names judges the names

  # canon: {"schema":1,"at":"2026-12-29T14:22:15Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:closed-verbs
  @case:happy
  @proof:package
  @flow:closed-verbs.F2
  @checker.names.03
  Scenario: A tool that declares 2.0 is advised of a wrong name and still meets the level
    Given a spec file of a tool of 2.0 with a verb no list has
    When its author checks it
    Then L1.names is a failed SHOULD that says to use check, and the level is met

  # canon: {"schema":1,"at":"2026-12-29T14:22:15Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:closed-verbs
  @case:failure
  @proof:package
  @flow:closed-verbs.F1
  @checker.names.04
  Scenario: A verb that is not listed, compound or declared is refused with the verb to use
    Given a collection with an operation whose verb is tag, show, purge or list-changes
    When the names are judged
    Then each is refused, and the refusal of show says get

  # canon: {"schema":1,"at":"2026-12-29T14:22:15Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:closed-verbs
  @case:failure
  @proof:package
  @flow:closed-verbs.F3
  @checker.names.05
  Scenario: A declaration of a listed, replaced, unused or twice declared word is refused
    Given a tree that declares show, a listed word, a word twice or a word nothing uses
    When the names are judged
    Then each declaration is refused

  # canon: {"schema":1,"at":"2026-12-29T14:22:15Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:closed-verbs
  @case:failure
  @proof:package
  @flow:closed-verbs.F1
  @checker.names.06
  Scenario: A collection that is not plural and declares no singular is refused
    Given a collection named people without a singular
    When the names are judged
    Then it is refused with both ways out

  # canon: {"schema":1,"at":"2026-12-29T14:22:15Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:closed-verbs
  @case:failure
  @proof:package
  @flow:closed-verbs.F1
  @checker.names.07
  Scenario: A change of state that is not on one item or does not answer it is advised
    Given a cancel on the collection, or one that reads or answers another thing
    When the names are judged
    Then it is advised and never fails the level

  # canon: {"schema":1,"at":"2026-12-29T14:22:15Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:closed-verbs
  @case:failure
  @proof:package
  @flow:closed-verbs.F1
  @checker.names.08
  Scenario: A search that lacks its query, its paging or its items is advised
    Given a search without query, or whose data holds no items of the collection
    When the names are judged
    Then it is advised and never fails the level

  # canon: {"schema":1,"at":"2026-12-29T14:22:15Z","actor":{"agent_id":"atip-help-budget"}}
  @subject:closed-verbs
  @case:happy
  @proof:package
  @flow:closed-verbs.F1
  @checker.names.09
  Scenario: Every form of verb and name passes
    Given a tree with every form of verb and name
    When the names are judged
    Then nothing is refused
