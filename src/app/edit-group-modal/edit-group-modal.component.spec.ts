import { ComponentFixture, TestBed } from '@angular/core/testing';
import { FormsModule } from '@angular/forms';
import { NgbActiveModal, NgbModalModule } from '@ng-bootstrap/ng-bootstrap';
import { ToastrModule } from 'ngx-toastr';

import { EditGroupModalComponent } from './edit-group-modal.component';
import { GroupNameExistsValidator } from './validators/group-name-exists.directive';
import '../testing/tauri-stub';

describe('EditGroupModalComponent', () => {
  let component: EditGroupModalComponent;
  let fixture: ComponentFixture<EditGroupModalComponent>;

  beforeEach(async () => {
    await TestBed.configureTestingModule({
      imports: [
        FormsModule,
        NgbModalModule,
        // MemoryService/ErrorService dépendent de ToastrService et NgbModal.
        ToastrModule.forRoot(),
      ],
      declarations: [EditGroupModalComponent, GroupNameExistsValidator],
      providers: [NgbActiveModal],
    })
      .compileComponents();

    fixture = TestBed.createComponent(EditGroupModalComponent);
    component = fixture.componentInstance;
    fixture.detectChanges();
  });

  it('should create', () => {
    expect(component).toBeTruthy();
  });
});
