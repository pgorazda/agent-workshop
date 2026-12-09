extends GutTest
## Claude Code subagents in the app: the live hooks of a session in which two subagents work at the same time
## (`schema/examples/claude-code-hooks-subagents.jsonl`), after the bridge adapter (`claude-code-subagents.events.jsonl`), are
## played into the director. Each subagent's calls must show on its own helper penguin, the main penguin must not do them,
## and each helper must go when its own subagent stops, also after the main turn has ended.

const Trace := preload("res://test/support/trace.gd")
const Director := preload("res://src/core/director.gd")

const FIXTURE := "res://test/fixtures/claude-code-subagents.events.jsonl"
const READER := "agent-reader"
const TIMER := "agent-timer"
## The stations of the subagents' calls: the main penguin does none of these calls itself.
const SUBAGENT_STATIONS: Array[String] = ["Bookshelf", "Map table", "Forge", "Telescope"]
const DURATION := 20.0

var director: RefCounted
## For each agent id (the main penguin is "main") the labels of the stations it visited, in order. A helper counts only
## while it works on a call: a new helper first waits at the telescope with no call, and that is not a visit.
var visits: Dictionary
## For each step, the agent ids of the helpers that were there.
var helpers_by_step: Array[Array]
var most_penguins: int
## The first step at which the main penguin celebrates the end of its turn, or -1.
var main_cheers_at: int


func before_each() -> void:
	director = Director.new()
	visits = { }
	helpers_by_step = []
	most_penguins = 0
	main_cheers_at = -1
	var timeline: Array[Dictionary] = Trace.read_jsonl(FIXTURE)
	assert_eq(timeline.size(), 21, "the fixture holds the mapped events")
	Trace.play(director, timeline, DURATION, _record)


func _record(_now: float, d: RefCounted) -> void:
	most_penguins = maxi(most_penguins, d.penguin_count())
	var present: Array = []
	for helper: RefCounted in d.helpers():
		present.append(helper.agent)
	helpers_by_step.append(present)
	for penguin: RefCounted in d.penguins():
		if main_cheers_at == -1 and penguin.agent == "main" and penguin.activity == "cheer":
			main_cheers_at = helpers_by_step.size() - 1
	for actor: RefCounted in d.penguins() + d.helpers():
		var label: String = Trace.label_of(actor)
		if label == "" or (actor.is_helper and label != "flop" and str(actor._task.get("id", "")) == ""):
			continue
		var list: Array = visits.get(actor.agent, [])
		if list.is_empty() or list[list.size() - 1] != label:
			list.append(label)
		visits[actor.agent] = list


func _first_step_where(test: Callable) -> int:
	for i in helpers_by_step.size():
		if test.call(helpers_by_step[i]):
			return i
	return -1


func test_the_subagents_make_helpers_and_no_new_penguins() -> void:
	assert_eq(most_penguins, 1, "only the main agent is a penguin")


func test_each_subagents_calls_go_to_its_own_helper() -> void:
	# The last call of a subagent comes just before its SubagentStop: the helper must show it before it goes.
	assert_eq(visits.get(READER, []), ["Bookshelf"], "the reader's Read, and nothing else")
	assert_eq(visits.get(TIMER, []), ["Map table", "Forge", "flop", "Telescope"], "the timer's Grep, its failed Bash, its WebFetch")


func test_the_main_penguin_does_only_its_own_calls() -> void:
	var main: Array = visits.get("main", [])
	assert_has(main, "Helper desk", "the main agent's Task calls")
	assert_has(main, "Workbench", "the main agent's Edit")
	assert_has(main, "celebration", "the main turn ends")
	for station: String in SUBAGENT_STATIONS:
		assert_does_not_have(main, station, "a subagent's call must not move the main penguin")


func test_the_two_helpers_work_at_the_same_time() -> void:
	var both: int = _first_step_where(func(present: Array) -> bool: return present.has(READER) and present.has(TIMER))
	assert_gt(both, -1, "there is a moment with both helpers")


func test_the_helper_that_stops_first_goes_first_and_the_other_stays() -> void:
	var both: int = _first_step_where(func(present: Array) -> bool: return present.has(READER) and present.has(TIMER))
	var timer_alone: int = _first_step_where(func(present: Array) -> bool: return present == [TIMER])
	assert_gt(timer_alone, both, "after the reader stops, only the timer's helper is there")
	var reader_back: int = -1
	for i in range(maxi(timer_alone, 0), helpers_by_step.size()):
		if helpers_by_step[i].has(READER):
			reader_back = i
	assert_eq(reader_back, -1, "the reader's helper does not come back")


func test_the_background_helper_stays_after_the_main_turn_ends_and_then_goes() -> void:
	assert_gt(main_cheers_at, -1, "the main penguin celebrates")
	assert_has(helpers_by_step[main_cheers_at], TIMER, "the background subagent still works when the main turn ends")
	assert_eq(helpers_by_step[helpers_by_step.size() - 1], [], "no helper is left at the end")
