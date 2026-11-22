# Verification of the result selection and the plots

batman proposes a result from four methylation classifiers and draws the plots that a
pathologist uses to judge it. Both support a clinical interpretation, so both are verified
separately from the general test suite, against expectations written from the requirements and
not from the code. This page is the protocol: what is checked, how, what counts as a pass, and
what the checks have found.

| | |
|---|---|
| Scope | Result selection: SRS-DEC-001 to SRS-DEC-005, SRS-DEC-007, SRS-ING-002, SRS-SNP-002, SRS-SNP-003. Plots: SRS-RPT-006, SRS-RPT-013, SRS-SNP-005 |
| Hazards | HAZ-026 (wrong result selected or reported), HAZ-025 (a plot misrepresents the data); controls RCM-026 and RCM-025 |
| Suites | `tests/verify_decision.rs`, `tests/verify_scenarios.rs`, `tests/verify_charts.rs`, sharing `tests/common/mod.rs` |
| Fault injection | `tools/fault_injection.py` |
| Run | `cargo nextest run -E 'binary(verify_decision) \| binary(verify_scenarios) \| binary(verify_charts)'`, then `python3 tools/fault_injection.py --out faults.md` |

## Strategy

Three layers, each answering a different question.

1. **Does batman follow the rules for every possible input?** An independent reference
   implementation of the decision rules is compared with batman on every combination of
   classifier states.
2. **Does a run look the way a reviewer expects over time?** Ten clinical scenarios are
   written as ROBIN score files with the expected result at 30 min, 1 h, 2 h and 4 h, worked
   out by hand from the rules. The whole pipeline runs on them, from the files to the rendered
   report.
3. **Do the plots show the data?** Every drawn element is checked against values worked out
   in the test from the snapshot data and from decisions on snapshots frozen directly at each
   time point.

A fourth step checks the checks: deliberate errors are put into the source, one at a time, and
every one must make the suites fail.

### Independence of the oracle

The reference implementation (`mod reference` in `tests/verify_decision.rs`) is written from
the requirement text. It shares no code with `src/decide/`: it has its own tier, gate,
stability and integration logic over a small description of each classifier's state, and
quotes the requirement each part implements. batman, in contrast, is run end to end on
snapshots built from those states. The chart checks likewise compute the time axis, the
expected points and the expected headings themselves, and get the expected decision at a time
point by freezing a new snapshot at that time point, not by rewinding the 4 h snapshot as the
chart code does.

## Layer 1: every combination of classifier states

Each classifier takes one of these states:

| State | Built as |
|---|---|
| Missing | No score file |
| No result | A score file with no update before the cut-off |
| Low, medium | Score exactly on the low/medium threshold, stable, past the gate |
| High, not stable | Score exactly on the high threshold, one update short of stability |
| High and stable | Exactly the minimum updates and exactly the minimum minutes |
| High and stable, below the gate | CpG sites one below the gate (not for the random forest, which has no CpG count) |

Each result state is built for four classes: two of one CNS5 family with different types
(glioblastoma and astrocytoma), one of another family (medulloblastoma) and one label the
label map lacks. That gives 22 states per nanopore classifier and 18 for the random forest,
22³ × 18 = 191,664 combinations. Each combination also carries an update 60 s after the cut-off
with a score of 100 for another class, which must be ignored.

Every combination is decided under three rule variants (family level, two high classifiers,
discordant on a high in another family; type level; and no discordance rule), and batman's
state, family, type, supporting and contributing classifiers and candidates must equal the
reference. A property check runs every combination under `concordant_min_high` 1 to 4: a
stricter rule never makes a call where a looser one makes none, and a no-call never names a
class.

Boundary checks through files on disk, so that parsing and scaling are included:

| Check | Expected |
|---|---|
| Score equal to a tier threshold, including 0.57 and 0.29 against 57 and 29 | Tier reached (inclusive), after scaling 0–1 to 0–100 |
| CpG sites equal to the gate; one below | Passes; fails |
| Exactly the minimum updates and minutes; one update or one second fewer | Stable; not stable |
| Update exactly at the cut-off; 1 ms after | Used; not used |
| Two classes with equal top scores | The label that sorts first |
| Rows and columns of a score file shuffled | Same decision |

## Layer 2: clinical scenarios

The fixture rules apply: Sturgeon high at 95 and medium at 80; NanoDX and PanNanoDX high at 50
and medium at 25; the random forest high at 85 and medium at 65; a data gate of 5,000 CpG sites
(none for the random forest); stable after 3 updates over 15 min (random forest 2 over 30 min);
two high, stable classifiers for a concordant call, compared at the CNS5 family. Sturgeon, NanoDX
and PanNanoDX update every 10 min, the random forest every 20 min, and CpG sites grow by 1,000
per 10 min, so the gate is passed from 50 min.

| # | Scenario | 30 min | 1 h | 2 h | 4 h |
|---|---|---|---|---|---|
| S1 | Early concordant call: all four agree on glioblastoma | Indeterminate | Concordant, GBM | Concordant, GBM | Concordant, GBM |
| S2 | Late convergence: Sturgeon high from 100 min, NanoDX moves to GBM at 110 min, PanNanoDX at 150 min | Indeterminate | Indeterminate | Single classifier, GBM | Concordant, GBM |
| S3 | Discordant families: Sturgeon GBM, NanoDX medulloblastoma | Indeterminate | Discordant | Discordant | Discordant |
| S4 | One family, different types: Sturgeon GBM, the others astrocytoma | Indeterminate | Concordant, family only | Concordant, family only | Concordant, family only |
| S5 | Sturgeon's top class flips every update | Indeterminate | Indeterminate | Indeterminate | Indeterminate |
| S6 | Sturgeon high and stable in an unmapped label | Indeterminate | Indeterminate | Indeterminate | Indeterminate, with a warning naming the label |
| S7 | Never enough CpG sites (4,000), no random forest | Insufficient data | Insufficient data | Insufficient data | Insufficient data |
| S8 | NanoDX and PanNanoDX move to medulloblastoma after 2 h | Indeterminate | Concordant, GBM | Concordant, GBM | Discordant |
| S9 | PanNanoDX missing | Indeterminate | Concordant, GBM | Concordant, GBM | Concordant, GBM |
| S10 | Sturgeon's top two scores equal | Indeterminate | Concordant, GBM | Concordant, GBM | Concordant, GBM; Sturgeon's tie goes to AST and does not support |

For each scenario and time point, a snapshot is frozen and decided and must give the expected
state and class. A 4 h report is then rendered, and its headline, its time-point history (the
last entry of the ladder), the headings of its overview timeline and the text of page 2 must
give the expected result at each time point.

## Layer 3: the plots

| Element | Checked against |
|---|---|
| Time axis | T0 at the left edge, each time point at the centre of an equal column, linear in between; tick labels |
| Overview lines | One point per update at or before the cut-off, at its own time and top score |
| Overview markers | At each time point, the score, tier, stability (✔), data gate ("below gate") and ring (supporting the call) of that time point's own decision |
| Overview headings | Equal to the headline of a report issued at that time point |
| Text alternative | States the call at every time point |
| Classifier timelines | Threshold lines from the rules; class names; each class drawn only where it is in the top five, broken where it is not; markers and headings per time point |
| CpG sites | Points per update; one gate line per distinct gate in the rules, labelled with the classifiers it applies to; y range |
| Long runs | 600 updates: at most 200 points, the first and last update kept, every point a real update, a class absent for a third of the run left out there |
| Lineage bars (leukaemia) | Each bar is the sum of the class scores of that lineage |
| Rendered page | Every heading and marker label is printed |

## Fault injection

`tools/fault_injection.py` makes each of the errors below in the source, runs the three suites
and puts the file back. Every fault must make the suites fail. A fault whose text is no longer
in the source is reported as not applied and also fails the run, so the list must be kept up
to date with the code.

| Fault | Requirement | Injected error | Result |
|---|---|---|---|
| F01 | SRS-DEC-002 | High tier threshold made exclusive | caught |
| F02 | SRS-DEC-002 | Medium tier threshold made exclusive | caught |
| F03 | SRS-DEC-001 | Data gate made exclusive | caught |
| F04 | SRS-DEC-003 | Stability needs one update more | caught |
| F05 | SRS-DEC-003 | Stability needs a second more | caught |
| F06 | SRS-SNP-002 | Update exactly at the cut-off left out | caught |
| F07 | SRS-SNP-002 | Updates up to a minute after the cut-off used | caught |
| F08 | SRS-SNP-003 | Ties go to the label that sorts last | caught |
| F09 | SRS-DEC-004 | Unmapped label contributes | caught |
| F10 | SRS-DEC-001 | Result below the data gate contributes | caught |
| F11 | SRS-DEC-005 | Majority call reported as concordant | caught |
| F12 | SRS-DEC-005 | Discordance rule inverted | caught |
| F13 | SRS-DEC-005 | Type named although supporting types differ | caught |
| F14 | SRS-DEC-005 | No-data state reported as indeterminate | caught |
| F15 | SRS-DEC-007 | First reportable time from a medium tier | caught |
| F16 | SRS-ING-002 | Scores scaled without rounding | caught |
| F17 | SRS-SNP-005 | Rewound time points leave out the update at their cut-off | caught |
| F18 | SRS-RPT-006 | Time points drawn at the right edge of their columns | caught |
| F19 | SRS-RPT-006 | Lines drawn across gaps in the data | caught |
| F20 | SRS-RPT-006 | Downsampling drops the last update | caught |
| F21 | SRS-RPT-006 | Overview rings stable points instead of supporting ones | caught |
| F22 | SRS-RPT-006 | Overview labels omit a failed data gate | caught |
| F23 | SRS-RPT-006 | Classifier markers at the report's own score instead of the time point's | caught |
| F24 | SRS-RPT-006 | Gate line not taken from the rules | caught |
| F25 | SRS-RPT-013 | Lineage bar shows one class instead of the sum | caught |

Result of the run for this version: 25 of 25 faults caught.

## Defects found and fixed

The verification found these, and each is fixed in the same change:

| Defect | Effect | Fix |
|---|---|---|
| Scores were scaled from 0–1 to 0–100 by a float multiplication, so 0.57 became 56.99999… | A score on a threshold could fall into the tier below | Scaled scores are rounded to 6 decimals (SRS-ING-002) |
| With two families each backed by enough high, stable classifiers and the discordance rule off, the majority family was reported as concordant | A call with disagreement among the classifiers read as agreement | Such a call is a single-classifier (majority) call, with the other classes as candidates and "MAJORITY CALL · another class is also high and stable" in the headline (SRS-DEC-005) |
| A class that left the top five and came back was drawn as a line across the gap | The plot showed scores that were never reported | Lines are broken where the value is unknown (SRS-RPT-006) |
| Long class names in timeline headings were hyphenated | The printed heading did not match the call | Hyphenation is off in headings |

Two changes for clarity: overview marker labels say "below gate" when a classifier has not
passed its data gate, and the CpG plot draws one gate line per distinct gate instead of one for
all.

Observation: the random forest has no CpG count and a gate of 0, so it always passes its gate.
"Insufficient data" is therefore only reported when the random forest has no result. This
follows the rules as configured; a laboratory that wants a data gate for the random forest has
to give it one through another measure.

## Manual review of the example reports

Automated checks compare values; they do not show that a page reads correctly. Before a
release, a reviewer opens the example reports (`.github/scripts/issue-example.sh`, which CI also publishes, all profiles) and checks:

- [ ] Each time-point column of the overview shows the call that the headline would give at that time.
- [ ] Markers sit on their lines at the time-point centres; rings mark only supporting classifiers.
- [ ] No line crosses a gap; a class absent from the top five shows no line there.
- [ ] Threshold and gate lines are at the values in the rules and labelled.
- [ ] Colours, the key and the legend match; nothing overlaps or is cut off.
- [ ] Headings are complete words, not hyphenated, and fit their cards.
- [ ] A majority call, a discordant call and an insufficient-data report each read as such on page 1 and page 2.
- [ ] Lineage bars (leukaemia) agree with the class table.

## Acceptance

The verification passes when:

1. the three suites pass, with every one of the 191,664 combinations equal to the reference
   under each rule variant;
2. every scenario gives its expected result at every time point, in the decision, the headline,
   the ladder and the timeline;
3. every chart check passes;
4. every injected fault is caught and none is reported as not applied;
5. the manual review checklist is signed off for the release.

The suites run in CI with the rest of the tests. Fault injection takes about an hour, because
every fault rebuilds the crate; it is run before a release and whenever the decision or chart
code changes, and its report is kept with the release records.
