import { NodeType } from "./nodeType";

export class SetNodeDTO {
  public id: number;
  public name: string;
  public type: NodeType;

  constructor(id: number, name: string, type: NodeType) {
    this.id = id;
    this.name = name;
    this.type = type;
  }
}
